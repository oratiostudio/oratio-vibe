import { describe, expect, it } from "vitest";
import type { Item, Project, State, TrackedItem, TrackerKind } from "./types";
import { privacyLabel, visibilityOf, linkText, linksFor, blockerOf, blocked, groupByOrg, inFlight, isPrivate, needsYou, nextUp, orgOf, priorityOf, shown, withEvidence } from "./org";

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

describe("in flight and next up", () => {
  it("shows claims, partial items and pull requests, and flags a shared surface", () => {
    const a = proj("a", { tracked: [tracked("in-flight", item("t0", "queue/a — parse.rs", "partial"))], items: [item("i0", "Half done", "partial")],
      prs: [{ number: 5, title: "Add x", branch: "x", isDraft: false, url: "u", updatedAt: "", author: "me" }, { number: 6, title: "Bump", branch: "dependabot/x", isDraft: false, url: "u", updatedAt: "", author: "dependabot" }] });
    const b = proj("b", { tracked: [tracked("in-flight", item("t0", "queue/b — Parse.rs", "partial"))] });
    const rows = inFlight([a, b]);
    expect(rows.map((r) => r.kind)).toEqual(["claim", "partial", "pr", "claim"]);
    expect(rows[0].clash).toEqual(["b"]);
    expect(rows[3].clash).toEqual(["a"]);
  });
  it("puts a worktree's evidence on the pull request row of its branch, and only there", () => {
    const a = proj("a", { items: [item("i0", "Half done", "partial")],
      prs: [{ number: 5, title: "Add x", branch: "x", isDraft: false, url: "u", updatedAt: "", author: "me" }, { number: 7, title: "Add y", branch: "y", isDraft: false, url: "u", updatedAt: "", author: "me" }] });
    const ev = { verdict: "superseded" as const, reasons: ["content-identical: every one of the 2 file(s) the branch changed is identical in origin/main"] };
    const rows = withEvidence(inFlight([a]), { "/r/a": [{ path: "/w/x", branch: "x", evidence: ev }], "/r/other": [{ path: "/w/y", branch: "y", evidence: ev }] });
    expect(rows.map((r) => [r.kind, r.evidence?.verdict])).toEqual([["partial", undefined], ["pr", "superseded"], ["pr", undefined]]);
    expect(rows[1].evidence?.reasons[0]).toMatch(/^content-identical/);
  });
  it("takes the first ready items per repository", () => {
    const p = proj("a", { items: [item("i0", "One"), item("i1", "Two"), item("i2", "Three"), item("i3", "Four")], queue: { ready: ["i0", "i1", "i2", "i3"].map((id) => ({ id, hash: id })), onHold: [] } });
    expect(nextUp([p]).map((r) => r.text)).toEqual(["One", "Two", "Three"]);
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
  it("says inferred in words and lists declared links first", () => {
    expect(linkText(link({}))).toBe("acme/decisions informs acme/api (decisions)");
    expect(linkText(link({ type: null, what: "", inferred: true }))).toBe("acme/decisions refers to acme/api — inferred");
    const a = proj("decisions");
    const report = { links: [link({ inferred: true, type: null }), link({}), link({ fromPath: "/r/elsewhere" })], warnings: [] };
    const got = linksFor(report, [a]);
    expect(got.map((l) => l.inferred)).toEqual([false, true]);
  });
});
