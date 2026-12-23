import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { GroupGraph } from "../components/GroupGraph";
import type { Graph, Piece } from "./graph";
import { dependsOn, stripOf } from "./strip";
import type { LinkReport, Project, RepoLink } from "./types";
import type { Note } from "./watch";
import type { Work } from "./work";

const proj = (name: string, o: Partial<Project> = {}) => ({ path: `/r/${name}`, name, git: true, gh: "ok", prs: [], items: [], manifest: { state: "valid", value: { visibility: "public" } }, ...o }) as unknown as Project;
const llama = proj("llama", { manifest: { state: "absent" } }), web = proj("web");
const note = (o: Partial<Note> = {}): Note => ({ error: null, readAt: 1, githubAt: 1, githubError: null, github: { pulls: [], merged: [], whole: true } as unknown as Note["github"], ...o });
const read = { found: { list: [] }, error: null, readAt: 1 };
const work = (o: object = {}) => ({ generation: 1, sessions: read, runner: { ...read, found: { list: [], truncated: false } }, ...o }) as unknown as Work;
const places: Piece["place"][] = ["approve", "approve", "build", "checks", "checks", "checks", "review", "pullOpen", null];
const graph: Graph = { pieces: places.map((place, i) => ({ key: `k${i}`, itemId: null, place, signs: [] })), held: 0, oldBranches: 0 };
const link = (from: string, to: string, o: Partial<RepoLink> = {}): RepoLink => ({ from, to, fromPath: `/r/${from}`, toPath: `/r/${to}`, type: "depends-on", what: "", inferred: false, evidence: [], ...o });
const cites = (n: string) => ({ project: "", file: "", line: 1, note: n });
const report = (...links: RepoLink[]): LinkReport => ({ links, warnings: [] });

describe("the counts of a project", () => {
  it("are those of its graph", () => {
    expect(stripOf(web, graph, note(), work(), false)).toEqual({ counts: { approve: 2, build: 1, checks: 3, review: 1, merge: 0 }, nowhere: 2, notes: [] });
  });
  it("need every source that could change them", () => {
    const none = { approve: null, build: null, checks: null, review: null, merge: null };
    const cases: [string, ReturnType<typeof stripOf>, RegExp][] = [
      ["pull requests off", stripOf({ ...web, gh: "off" } as Project, graph, note({ github: null }), work(), false), /“GitHub PRs” is off/],
      ["pull requests failed", stripOf({ ...web, gh: "timed out" } as unknown as Project, graph, note(), work(), false), /could not be read \(timed out\)/],
      ["checks not read yet", stripOf(web, graph, note({ github: null }), work(), false), /not read yet/],
      ["a part failed", stripOf(web, graph, note({ github: { pulls: [], merged: [], whole: false } as unknown as Note["github"] }), work(), false), /Not all checks and merges were read/],
      ["GitHub failed again", stripOf(web, graph, note({ githubError: "down" }), work(), false), /GitHub could not be read again/],
      ["project failed", stripOf(web, graph, note({ error: "gone" }), work(), false), /project could not be read/],
      ["runner failed", stripOf(web, graph, note(), work({ runner: { found: null, error: "x", readAt: null } }), false), /lead runner's jobs could not be read/],
      ["nothing read", stripOf(web, graph, note(), null, false), /not read yet/],
      ["no graph yet", stripOf(web, undefined, note(), work(), false), /^$/],
    ];
    for (const [name, s, why] of cases) {
      expect(s.counts, name).toEqual(none);
      expect(s.nowhere, name).toBeNull();
      expect(s.notes.join("\n"), name).toMatch(why);
    }
  });
  it("keep the later steps when only the sessions failed", () => {
    const s = stripOf(web, graph, note(), work({ sessions: { ...read, error: "x" } }), false);
    expect(s.counts).toEqual({ approve: null, build: null, checks: 3, review: 1, merge: 0 });
    expect(s.notes).toEqual(["⚠ Claude Code sessions could not be read."]);
  });
  it("do not wait for GitHub where there is none, or for a tool that is not installed", () => {
    for (const o of [{ git: false }, { gh: "no-remote" }]) {
      const s = stripOf({ ...web, ...o } as Project, graph, note({ github: null }), work({ sessions: { ...read, found: null }, runner: { ...read, found: null } }), false);
      expect(s).toMatchObject({ counts: { approve: 2, merge: 0 }, notes: [] });
    }
  });
});

describe("what a project depends on", () => {
  const group = ["/r/web", "/r/llama"];
  it("says whether it is declared or worked out, declared first", () => {
    expect(dependsOn(report(link("web", "llama")), "/r/web", group)).toEqual([{ path: "/r/llama", how: "declared" }]);
    const guess = link("web", "llama", { inferred: true, type: null, evidence: [cites("cites Q1"), cites("depends on llama")] });
    expect(dependsOn(report(guess), "/r/web", group)).toEqual([{ path: "/r/llama", how: "worked out from its task list" }]);
    expect(dependsOn(report(guess, link("web", "llama")), "/r/web", group)).toEqual([{ path: "/r/llama", how: "declared" }]);
  });
  it("leaves out citations, other kinds of link, other projects and other groups", () => {
    const l = report(link("web", "llama", { inferred: true, type: null, evidence: [cites("cites o/llama#1")] }), link("web", "llama", { type: "informs" }), link("llama", "web"), link("web", "far"), link("web", "web"));
    expect(dependsOn(l, "/r/web", group)).toEqual([]);
  });
});

describe("the lines on Program", () => {
  const show = (hidePrivate: boolean, projects = [llama, web]) => renderToStaticMarkup(createElement(GroupGraph, {
    projects, graphs: { "/r/web": graph, "/r/llama": graph }, notes: { "/r/web": note(), "/r/llama": note({ githubError: "llama" }) }, work: work(),
    links: report(link("web", "llama")), hidePrivate, onOpen: () => {},
  }));
  it("give each project its counts and what it depends on", () => {
    const rows = show(false).split("<tr>").slice(2);
    expect(rows).toHaveLength(2);
    expect(rows[0].match(/not known/g)).toHaveLength(6);
    expect(rows[1]).toContain("<b>3</b>");
    expect(rows[1]).toContain("(declared)");
    expect(show(false, [])).toBe("");
  });
  it("mask the names of private projects", () => {
    const html = show(true);
    expect(html).not.toContain("llama");
    expect(html).toContain("Private project");
    expect(html).toContain("web");
  });
});
