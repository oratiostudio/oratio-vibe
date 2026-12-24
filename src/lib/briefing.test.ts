import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { WhatIsStuck, WhatMoved } from "../components/Briefing";
import { askedFor, movedGap, movedText, stuck, stuckGaps, type BriefChange, type Moved } from "./briefing";
import type { GithubLook } from "./checks";
import type { Project } from "./types";
import type { Note } from "./watch";
import type { Work } from "./work";

vi.mock("./api", async (real) => ({ ...(await real<object>()), isDesktop: true }));

const NOW = Date.parse("2026-12-23T12:00:00Z");
const DAY = 86_400_000;
const ago = (days: number) => new Date(NOW - days * DAY).toISOString();
const project = (name: string, o: object = {}) => ({
  path: `/r/${name}`, name, git: true, gh: "ok", remote: `https://github.com/o/${name}`, items: [], prs: [], lastCommitTs: NOW / 1000,
  manifest: { state: "valid", value: { visibility: "public" } }, ...o,
}) as unknown as Project;
const pr = (number: number, days = 0) => ({ number, title: `Secret ${number}`, isDraft: false, updatedAt: ago(days), author: "me", branch: "b", url: "" });
const look = (o: Partial<GithubLook> = {}): GithubLook => ({ branchHead: "h", branch: "passed", pulls: [], merged: [], whole: true, ...o });
const note = (github: GithubLook | null, o: Partial<Note> = {}): Note => ({ error: null, readAt: 1, githubAt: 1, githubError: null, github, ...o });
const change = (n: number, o: Partial<BriefChange> = {}): BriefChange => ({ sha: `s${n}`, title: `Secret change ${n}`, when: NOW / 1000 - n, how: { kind: "pull", number: n, base: null }, attention: [], verdict: null, ...o });
const moved = (name: string, changes: BriefChange[], o: Partial<Moved> = {}): Moved => ({ path: `/r/${name}`, changes, total: changes.length, flagged: 0, readTo: NOW / 1000 - 3600, whole: true, current: true, error: null, ...o });
const jobs = (...states: string[]): Work => ({
  generation: 1, sessions: { found: null, error: null, readAt: 1 },
  runner: { found: { list: states.map((state, id) => ({ path: null, id, repository: "o/other", itemId: "", state, pr: null, updatedAt: 0 })), truncated: false }, error: null, readAt: 1 },
});

describe("what moved", () => {
  it("is asked for projects on GitHub, with the newest commit there", () => {
    const all = [project("a"), project("b", { gh: "no-remote" }), project("c")];
    expect(askedFor(all, { "/r/a": note(look()) })).toEqual([{ path: "/r/a", head: "h" }, { path: "/r/c", head: null }]);
  });
  it("counts, and says how far it was read", () => {
    expect(movedText(moved("a", [change(1)]))).toBe("1 change landed");
    expect(movedText(moved("a", [change(1), change(2), change(3)], { flagged: 1 }))).toBe("3 changes landed, 1 needs a look");
    expect(movedGap(moved("a", []), NOW, false)).toBe("");
    expect(movedGap(moved("a", [], { current: false }), NOW, false)).toBe("Read up to 1 h ago; what landed later may be missing.");
    expect(movedGap(moved("a", [], { whole: false }), NOW, false)).toContain("Part of this period");
    expect(movedGap(moved("a", [], { readTo: null }), NOW, false)).toContain("not read yet");
    expect(movedGap(moved("a", [], { error: "/secret" }), NOW, true)).not.toContain("secret");
  });

  const base = { notes: {}, work: null, useGh: true, unread: 0, onOpen: () => {}, days: 7, onDays: () => {}, error: null, now: NOW };
  const draw = (projects: Project[], list: Moved[] | null, o: object = {}) => renderToStaticMarkup(createElement(WhatMoved, { ...base, projects, moved: list, hidePrivate: true, ...o }));
  it("claims that nothing landed only when everything was read", () => {
    expect(draw([project("a")], [moved("a", [])])).toContain("Nothing landed in this period.");
    expect(draw([project("a")], [moved("a", [], { readTo: null })])).toContain("Nothing landed in what was read.");
    expect(draw([project("a")], [moved("a", [])], { unread: 1 })).toContain("in what was read.");
    expect(draw([project("a")], null)).toContain("Reading the saved records");
    expect(draw([project("a")], null, { error: "/x" })).toContain("could not be read");
    expect(draw([], [])).toContain("No project is on GitHub");
  });
  it("hides the titles of private projects", () => {
    const secret = project("a", { manifest: { state: "absent" } });
    expect(draw([secret], [moved("a", [change(1)])])).not.toContain("Secret");
    expect(draw([secret], [moved("a", [change(1)])], { hidePrivate: false })).toContain("Secret change 1");
    expect(draw([project("a")], [moved("a", [change(1)])])).toContain("Secret change 1");
  });
});

describe("what is stuck", () => {
  const texts = (projects: Project[], notes: Record<string, Note> = {}, work: Work | null = null, everything = true) => stuck(projects, notes, work, everything, NOW).map((r) => `${r.label}: ${r.hidden}`);
  it("lists failed checks before what is only quiet", () => {
    const p = project("a", { prs: [pr(1, 9), pr(2), pr(3, 1)] });
    const n = { "/r/a": note(look({ branch: "failed", pulls: [{ number: 2, head: "x", checks: "failed" }, { number: 3, head: "x", checks: "passed" }] })) };
    expect(texts([p], n)).toEqual(["Checks failed: The default branch", "Checks failed: PR #2", "Quiet: PR #1, not touched for 9 days"]);
  });
  it("lists work in progress only in a project that stands still", () => {
    const items = [{ state: "partial" }, { state: "partial" }, { state: "todo" }];
    expect(texts([project("a", { items, lastCommitTs: NOW / 1000 - 20 * 86_400 })])).toEqual(["Quiet: 2 items in progress, and no commit for 20 days"]);
    expect(texts([project("a", { items })])).toEqual([]);
  });
  it("lists stopped jobs, but not those that wait for a decision, and others only on the whole of Home", () => {
    expect(texts([], {}, jobs("parked", "needs decision", "building", "failed"))).toHaveLength(2);
    expect(texts([], {}, jobs("parked"), false)).toEqual([]);
  });
  it("says what could hide something", () => {
    expect(stuckGaps([project("a")], { "/r/a": note(look()) }, null, true)).toEqual([]);
    expect(stuckGaps([project("a")], {}, null, true)[0]).toContain("1 project were not read in full");
    expect(stuckGaps([project("a")], {}, null, false)[0]).toContain("GitHub PRs is off");
    expect(stuckGaps([project("a", { gh: "no-remote" })], {}, null, true)).toEqual([]);
  });
  it("claims nothing is stuck only when everything was read, and masks titles", () => {
    const draw = (p: Project, n: Record<string, Note>) => renderToStaticMarkup(createElement(WhatIsStuck, { projects: [p], notes: n, work: null, useGh: true, hidePrivate: true, unread: 0, onOpen: () => {}, now: NOW }));
    expect(draw(project("a"), { "/r/a": note(look()) })).toContain("Nothing is stuck.");
    expect(draw(project("a"), {})).toContain("Nothing is stuck in what was read.");
    const secret = draw(project("a", { manifest: { state: "absent" }, prs: [pr(1, 9)] }), {});
    expect(secret).toContain("PR #1, not touched");
    expect(secret).not.toContain("Secret");
  });
});
