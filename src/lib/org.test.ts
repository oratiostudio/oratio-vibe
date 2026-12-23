import { describe, expect, it } from "vitest";
import type { Item, Project, State, TrackedItem, TrackerKind } from "./types";
import { privacyLabel, visibilityOf, linkText, blockerOf, blocked, groupByOrg, isPrivate, needsYou, orgOf, priorityOf, shown, clashes, pullsNote, pullsOf, tally } from "./org";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { OrgView } from "../components/OrgView";

const item = (id: string, text: string, state: State = "todo", rowId: string | null = null): Item =>
  ({ id, text, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: id, rowId });
const tracked = (kind: TrackerKind, i: Item): TrackedItem => ({ kind, item: i });
function proj(name: string, o: Partial<Project> & { vis?: "public" | "private"; org?: string } = {}): Project {
  const { vis, org, ...rest } = o;
  return {
    path: `/r/${name}`, name, git: true, githubDir: false, agentic: true, signals: [], branch: "main", defaultBranch: "main", dirty: 0,
    remote: null, lastCommitTs: 0, worktrees: 1, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, percent: 0, codeTodos: [],
    codeTodoTotal: 0, sources: [], branches: [], prs: [], gh: "off", queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
    manifest: vis || org ? { state: "valid", value: { schema: 1, org: org ?? null, visibility: vis ?? "unknown", trackers: [], links: [] } } : { state: "absent" },
    tracked: [], noTracker: false, ...rest,
  };
}

describe("org grouping", () => {
  it("uses the manifest org, then the remote owner, then Local", () => {
    expect(orgOf(proj("a", { org: "acme" }))).toBe("acme");
    expect(orgOf(proj("b", { remote: "git@github.com:oratio/b.git" }))).toBe("oratio");
    expect(orgOf(proj("c", { remote: "https://github.com/oratio/c" }))).toBe("oratio");
    expect(orgOf(proj("d"))).toBe("Local");
    const g = groupByOrg([proj("d"), proj("a", { org: "zed" }), proj("b", { org: "acme" })]);
    expect(g.map(([o]) => o)).toEqual(["acme", "zed", "Local"]);
  });
  it("treats unknown visibility as private", () => {
    expect(isPrivate(proj("a"))).toBe(true);
    expect(isPrivate(proj("a", { vis: "public" }))).toBe(false);
  });

  it("combines the manifest with GitHub's answer, failing closed", () => {
    const seen = (vis: "public" | "private" | undefined, githubVisibility?: "public" | "private" | "internal" | "unknown") =>
      visibilityOf({ ...proj("a", { vis }), githubVisibility });
    expect(seen(undefined, "public")).toBe("public");
    expect(seen(undefined, "internal")).toBe("internal");
    expect(seen(undefined, "unknown")).toBe("unknown");
    expect(seen("public", "private")).toBe("private");
    expect(seen("public", "internal")).toBe("internal");
    expect(seen("public", "unknown")).toBe("public");
    expect(seen("private", "public")).toBe("private");
    expect(visibilityOf({ ...proj("a", { vis: "public" }), gh: "unread" })).toBe("unknown");
    expect(visibilityOf({ ...proj("a"), manifest: { state: "invalid", value: "x" }, githubVisibility: "public" })).toBe("unknown");
    expect(isPrivate({ ...proj("a"), githubVisibility: "internal" })).toBe(true);
    expect((["public", "private", "internal", "unknown"] as const).map(privacyLabel)).toEqual([null, "private", "internal", "visibility unknown"]);
  });
});

describe("needs you", () => {
  it("lists open owner and decision rows with priority and what they block, across repositories", () => {
    const decisions = proj("decisions", { vis: "private", tracked: [
      tracked("owner", item("t0", "Q54 P1 Decide pricing", "todo", "Q54")),
      tracked("decisions", item("t1", "HD-9 Pick a licence", "done", "HD-9")),
      tracked("procedure", item("t2", "Tag the release")),
    ] });
    const api = proj("api", { vis: "public", items: [item("i0", "Ship billing (blocked, owner decision Q54)", "blocked")] });
    const rows = needsYou([decisions, api]);
    expect(rows).toHaveLength(1);
    expect(rows[0].priority).toBe("P1");
    expect(rows[0].private).toBe(true);
    expect(rows[0].blocks).toEqual([{ project: "api", text: "Ship billing (blocked, owner decision Q54)" }]);
  });
  it("adds queue items held for a person but not claims or dependencies", () => {
    const p = proj("app", { items: [item("i0", "Get a certificate"), item("i1", "Claimed work"), item("i2", "Needs api")], queue: { ready: [], onHold: [
      { id: "i0", reason: "needs a person: certificate" }, { id: "i1", reason: "claimed by open pull request #3" }, { id: "i2", reason: "depends on api: Ship v2" },
    ] } });
    expect(needsYou([p]).map((r) => r.text)).toEqual(["Get a certificate"]);
  });
  it("sorts by priority, then by how much a row blocks", () => {
    const p = proj("p", { tracked: [tracked("owner", item("t0", "Q2 later")), tracked("owner", item("t1", "Q1 P0 now", "todo", "Q1"))] });
    expect(needsYou([p]).map((r) => r.rowId ?? "")).toEqual(["Q1", ""]);
  });
});

describe("blocked", () => {
  it("groups by blocker, largest group first", () => {
    expect(blockerOf("Ship it, blocked by legal review.")).toBe("legal review");
    expect(blockerOf("Plain text")).toBeNull();
    const a = proj("a", { items: [item("i0", "One blocked by Q54", "blocked"), item("i1", "Two blocked by Q54", "blocked"), item("i2", "Three", "blocked")] });
    const b = proj("b", { items: [item("i0", "Four waiting on Q54", "blocked")] });
    const g = blocked([a, b]);
    expect(g[0].by).toBe("Q54");
    expect(g[0].rows.map((r) => r.project)).toEqual(["a", "a", "b"]);
    expect(g[1].by).toBe("No reason given");
  });
});

describe("the Organization page's numbers", () => {
  const pr = (number: number) => ({ number, title: "Secret title", branch: "x", isDraft: false, url: "u", updatedAt: "", author: "me" });
  const a = proj("a", { org: "acme", counts: { done: 6, partial: 2, todo: 1, blocked: 1 }, gh: "ok", prs: [pr(1), pr(2)] });
  const b = proj("b", { org: "acme", counts: { done: 0, partial: 0, todo: 6, blocked: 4 }, gh: "error: no" });
  const c = proj("c", { org: "acme", counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, gh: "ok" });

  it("adds up the repositories, and says when pull requests are not known", () => {
    expect(tally([a, b, c])).toEqual({ done: 6, partial: 2, todo: 7, blocked: 5, prs: 2, prsUnknown: 1, percent: 35 });
    expect(tally([c]).percent).toBeNull();
    expect([a, b, c].map(pullsOf)).toEqual([2, null, 0]);
  });
  it("flags one area claimed in two repositories, not twice in one", () => {
    const claim = (s: string) => tracked("in-flight", item("t0", `queue/x — ${s}`, "partial"));
    expect(clashes([proj("a", { tracked: [claim("parse.rs"), claim("only.rs"), claim("only.rs")] }), proj("b", { tracked: [claim("Parse.rs")] })]))
      .toEqual([{ surface: "parse.rs", projects: ["a", "b"], private: true }]);
  });

  const remote = { orgs: [], setOrg: () => {}, projects: [], unreadable: 0, skipped: 0 };
  const html = (ps: Project[], o = {}) => renderToStaticMarkup(createElement(OrgView, {
    slots: Object.fromEntries(ps.map((p) => [p.path, { data: p, loading: false }])), groups: [{ name: "Platform", projects: [a.path] }], remote, useGh: true, scanning: false,
    links: { links: [], warnings: [] }, themeTick: 0, hidePrivate: false, onShowGroup: () => {}, onOpen: () => {}, ...o,
  }));
  const cells = (h: string, row: string) => [...h.slice(h.indexOf(row)).split("</tr>")[0].matchAll(/<td class="num[^>]*>(?:<span[^>]*>)?([^<]*)/g)].map((m) => m[1]);
  it("shows the totals over the columns they add up, and one row per repository", () => {
    const h = html([a, b, c]);
    expect(cells(h, "3 repositories")).toEqual(["2", "7", "5", "6", "2"]);
    expect(cells(h, "Open a").slice(0, 5)).toEqual(["2", "1", "1", "6", "2"]);
    expect(cells(h, "Open b").slice(0, 5)).toEqual(["0", "6", "4", "0", "–"]);
    expect(h).toContain("No task list");
    expect(h).toContain("See the projects in Platform");
    expect(h).toContain("could not be read for 1 of 3");
    // nothing tracked is unknown, not zero
    expect(cells(html([c]), "1 repository")).toEqual(["–", "–", "–", "–", "0"]);
  });
  it("says why a pull request count is missing", () => {
    const off = proj("off", { gh: "off" }), away = proj("away", { path: "remote:acme/away", gh: "remote" });
    expect(pullsNote([a, c], true)).toBe("");
    expect(pullsNote([a, off], false)).toMatch(/turn on GitHub PRs/);
    expect(pullsNote([a, off], true)).toBe("Pull requests were not asked for in 1 of 2: scan again. The total leaves these out.");
    const folder = proj("folder", { git: false, gh: "off" });
    expect([pullsNote([a, folder], true), pullsNote([a, folder], false)]).toEqual(["", ""]);
    expect(pullsNote([a, away], true)).not.toMatch(/could not/);
  });
  it("lists no items or pull requests: those are on Home and the project pages", () => {
    const h = html([proj("a", { org: "acme", items: [item("i0", "Secret plan", "blocked")], counts: { done: 0, partial: 0, todo: 0, blocked: 1 }, gh: "ok", prs: [pr(1)] })]);
    expect(h).not.toMatch(/Secret/);
  });
  it("opens on the organization with most repositories", () => {
    expect(html([proj("z", { org: "aaa" }), a, b])).toMatch(/<h2[^>]*>acme</);
  });
});

describe("hide private", () => {
  const r = { text: "Secret plan", private: true, rowId: "Q54" };
  it("masks text of private rows only, and keeps the id", () => {
    expect(shown(r, true)).toBe("Q54 — Private item");
    expect(shown({ ...r, rowId: null }, true)).toBe("Private item");
    expect(shown(r, false)).toBe("Secret plan");
    expect(shown({ ...r, private: false }, true)).toBe("Secret plan");
  });
  it("finds a priority", () => { expect(priorityOf("P2 fix")).toBe("P2"); expect(priorityOf("UP20")).toBeUndefined(); });
});

describe("links", () => {
  const link = (o: Partial<import("./types").RepoLink>): import("./types").RepoLink => ({ from: "acme/decisions", to: "acme/api", fromPath: "/r/decisions", toPath: "/r/api", type: "informs", what: "decisions", inferred: false, evidence: [], ...o });
  it("says inferred in words", () => {
    expect(linkText(link({}))).toBe("acme/decisions informs acme/api (decisions)");
    expect(linkText(link({ type: null, what: "", inferred: true }))).toBe("acme/decisions refers to acme/api — inferred");
  });
});
