import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { needBars, NeedList, NeedsHeading, NeedsYou } from "../components/NeedsYou";
import { homeNeeds, narrowed, unaskedPulls, unreadPulls } from "./needs";
import { byOwner, remoteState, askedOf } from "./useRemote";
import type { Item, Pr, Project, State, TrackerKind } from "./types";

const item = (id: string, text: string, state: State = "todo", rowId: string | null = null): Item =>
  ({ id, text, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: id, rowId });
const tracked = (kind: TrackerKind, i: Item) => ({ kind, item: i });
const pr = (number: number, title: string, o: Partial<Pr> = {}): Pr => ({ number, title, branch: "b", isDraft: false, url: "u", updatedAt: "", author: "me", ...o });
function proj(name: string, o: Partial<Project> & { pub?: boolean } = {}): Project {
  const { pub, ...rest } = o;
  return {
    path: `/r/${name}`, name, git: true, githubDir: false, agentic: true, signals: [], branch: "main", defaultBranch: "main", dirty: 0,
    remote: null, lastCommitTs: 0, worktrees: 1, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, percent: 0, codeTodos: [],
    codeTodoTotal: 0, sources: [], branches: [], prs: [], gh: "ok", queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
    manifest: pub ? { state: "valid", value: { schema: 1, org: null, visibility: "public", trackers: [], links: [] } } : { state: "absent" },
    tracked: [], noTracker: false, ...rest,
  };
}
const render = (projects: Project[], over: Partial<Parameters<typeof NeedsYou>[0]> = {}) =>
  renderToStaticMarkup(createElement(NeedsYou, { needs: homeNeeds(projects), projects, reading: 0, failed: 0, useGh: true, hidePrivate: false, onOpen: () => {}, ...over }));
const titled = (projects: Project[], over: Partial<Parameters<typeof NeedsYou>[0]> = {}) =>
  renderToStaticMarkup(createElement(NeedsHeading, { needs: homeNeeds(projects), projects, reading: 0, failed: 0, useGh: true, ...over }));
const listed = (projects: Project[], hidePrivate = false) => renderToStaticMarkup(createElement(NeedList, { needs: homeNeeds(projects), hidePrivate, onOpen: () => {} }));

const secret = () => proj("vault", {
  tracked: [tracked("decisions", item("t0", "Q7 Decide the zebra price", "todo", "Q7")), tracked("owner", item("t1", "Buy the walrus domain"))],
  items: [item("i0", "Ship llama export, blocked by the otter review", "blocked"), item("i1", "Get a certificate for the yak"), item("i2", "Answer the open question on ibex")],
  queue: { ready: [], onHold: [{ id: "i0", reason: "marked blocked" }, { id: "i1", reason: "needs a person or an account (certificate)" }, { id: "i2", reason: "cites an open question" }] },
  prs: [pr(4, "Add the gecko flag"), pr(5, "Draft moose", { isDraft: true }), pr(6, "Bump", { author: "dependabot" }), pr(7, "Bump2", { branch: "renovate/x" })],
});

describe("home needs", () => {
  it("splits decisions, approvals, reviews and blocked work across projects, each row once", () => {
    const n = homeNeeds([secret(), proj("web", { pub: true, prs: [pr(9, "Fix nav")] })]);
    expect(n.decisions.map((r) => r.id)).toEqual(["t0", "i2"]);
    expect(n.approvals.map((r) => r.id)).toEqual(["t1", "i1"]);
    expect(n.blocked.map((r) => [r.id, r.note])).toEqual([["i0", "blocked by: the otter review"]]);
    expect(n.reviews.map((r) => `${r.project} ${r.rowId}`)).toEqual(["vault PR #4", "web PR #9"]);
  });
  it("puts the most urgent first across orgs", () => {
    const a = proj("a", { remote: "git@github.com:aaa/a.git", tracked: [tracked("decisions", item("t0", "P2 later"))] });
    const b = proj("b", { remote: "git@github.com:zzz/b.git", tracked: [tracked("decisions", item("t0", "P0 now"))] });
    expect(homeNeeds([a, b]).decisions.map((r) => r.project)).toEqual(["b", "a"]);
  });
  it("does not call a missing reason a blocker", () => {
    const n = homeNeeds([proj("a", { items: [item("i0", "Ship it", "blocked")] })]);
    expect(n.blocked[0].note).toBe("No reason given");
  });
  it("counts checkouts that were never asked for pull requests", () => {
    expect(unaskedPulls([proj("a", { gh: "off" }), proj("b", { gh: "off", git: false }), proj("c")])).toBe(1);
  });
  it("counts projects whose pull requests could not be read", () => {
    expect(unreadPulls([proj("a", { gh: "no-gh" }), proj("b", { gh: "error: x" }), proj("c", { gh: "no-remote" }), proj("d", { gh: "off" })])).toBe(2);
  });
});

describe("Needs you on Home", () => {
  it("shows the four groups with their text", () => {
    const html = listed([secret()]);
    for (const s of ["2 decisions", "2 approvals and owner actions", "1 pull request to review", "1 blocked", "zebra", "walrus", "PR #4 Add the gecko flag", "blocked by: the otter review", "ROADMAP.md:1"]) expect(html).toContain(s);
    expect(html).not.toContain("moose");
  });
  it("masks everything read from a private project's text under Hide private, and only that", () => {
    const all = [secret(), proj("web", { pub: true, prs: [pr(9, "Fix nav")] })];
    const html = listed(all, true) + render(all, { hidePrivate: true });
    for (const s of ["zebra", "walrus", "llama", "otter", "yak", "certificate", "ibex", "gecko", "ROADMAP.md"]) expect(html).not.toContain(s);
    expect(html).toContain("Q7 — Private item");
    expect(html).toContain("PR #4 — Private item");
    expect(html).toContain("PR #9 Fix nav");
  });
  it("shows a bar for each project instead of its rows, the longest first, with the words for a screen reader", () => {
    const many = proj("a", { prs: [1, 2, 3, 4, 5, 6, 7].map((n) => pr(n, `t${n}`)) });
    const html = render([proj("b", { prs: [pr(1, "one")] }), many, proj("quiet")]);
    expect([...html.matchAll(/class="barrow"[^>]*aria-label="([^"]+)"/g)].map((m) => m[1])).toEqual(["a: 7 to review. Show the list", "b: 1 to review. Show the list"]);
    expect(html).toContain("See all 8");
    expect(html).not.toContain("t3");
    const [bar] = needBars(homeNeeds([secret()]), false);
    expect(bar.parts.map((p) => p.words)).toEqual(["4 waiting for an answer", "1 to review", "1 blocked"]);
  });
  it("keeps repositories that are no project here apart, and joins them only while names are hidden", () => {
    const job = (project: string) => ({ ...homeNeeds([secret()]).decisions[0], path: "", project, private: true });
    const n = { ...homeNeeds([]), jobs: [job("o/a"), job("o/b")] };
    expect(needBars(n, false).map((b) => b.label)).toEqual(["o/a", "o/b"]);
    expect(needBars(n, true).map((b) => b.label)).toEqual(["Private repository"]);
  });
  it("draws eight bars at most, and says how many are left out", () => {
    const html = render(Array.from({ length: 10 }, (_, i) => proj(`p${i}`, { prs: [pr(1, "x")] })));
    expect(html.match(/class="barrow"/g)).toHaveLength(8);
    expect(html).toContain("2 more projects have something for you");
  });
  it("opens exactly the rows behind a bar", () => {
    const n = narrowed(homeNeeds([secret(), proj("web", { prs: [pr(9, "Fix nav")] })]), (r) => r.path === "/r/web");
    expect([n.reviews.length, n.blocked.length, n.decisions.length, n.approvals.length]).toEqual([1, 0, 0, 0]);
  });
  it("disables a repository that is not checked out", () => {
    expect(listed([proj("far", { path: "remote:o/far", tracked: [tracked("owner", item("t0", "Sign"))] })])).toContain("disabled");
  });
  it("says nothing needs you only when everything was read", () => {
    expect(render([proj("a")])).toContain("Nothing needs you: no open decisions");
    for (const over of [{ reading: 2 }, { scanning: true }, { failed: 1 }, { useGh: false }, { paused: true }, { held: 1 }, { stale: 1 }, { projects: [{ ...proj("a"), gh: "unread" } as Project] }, { remoteMissed: 1 }]) {
      const html = render([proj("a")], over);
      expect(html).toContain("in what has been read so far");
      expect(html).not.toContain("Nothing needs you: no");
    }
    expect(render([proj("a", { gh: "error: x" })])).toContain("could not be read for 1 project");
    expect(render([], { reading: 3 })).toContain("Reading projects");
    expect(render([], { scanning: true })).toContain("Reading projects");
    const unasked = render([proj("a", { gh: "off" })]);
    expect(unasked).toContain("not read yet for 1 project");
    expect(unasked).not.toContain("Nothing needs you: no");
    const far = render([proj("far", { path: "remote:o/far", git: false, gh: "remote", remoteOnly: true })]);
    expect(far).toContain("not read for 1 repository that is not checked out");
    expect(far).not.toContain("Nothing needs you: no");
    expect(render([proj("a")], { useGh: false })).toContain("GitHub PRs is off");
  });
});

describe("Home heading", () => {
  const heading = (html: string) => /<h1[^>]*>(.*?)<\/h1>/.exec(html)![1];
  const prs = (n: number) => proj("a", { prs: Array.from({ length: n }, (_, i) => pr(i + 1, `t${i}`)) });

  it("counts in the singular, the plural and zero", () => {
    expect(heading(titled([prs(1)]))).toBe("1 thing needs you");
    expect(heading(titled([prs(7)]))).toBe("7 things need you");
    expect(heading(titled([proj("a")]))).toBe("Nothing needs you");
  });
  it("does not claim zero, or a final count, before everything is read", () => {
    for (const over of [{ reading: 2 }, { scanning: true }]) {
      expect(heading(titled([proj("a")], over))).toBe("Checking what needs you");
      expect(heading(titled([prs(2)], over))).toBe("2 things need you so far");
    }
    for (const over of [{ failed: 1 }, { useGh: false }, { paused: true }, { remoteMissed: 1 }]) expect(heading(titled([proj("a")], over))).toBe("Not everything has been read");
    expect(heading(titled([proj("a", { gh: "error: x" })]))).toBe("Not everything has been read");
  });
  it("gives each row one action named after its item", () => {
    const html = listed([secret()], true);
    expect(html).toContain('aria-label="Details: Private item (vault)"');
    expect(html.match(/<button/g)).toHaveLength(6);
  });
  it("does not claim zero while repositories not checked out are unanswered", () => {
    expect(heading(titled([proj("a")], { remoteState: "reading" }))).toBe("Checking what needs you");
    expect(heading(titled([prs(2)], { remoteState: "reading" }))).toBe("2 things need you so far");
    expect(heading(titled([proj("a")], { remoteState: "failed" }))).toBe("Not everything has been read");
  });
});

describe("remote repository state", () => {
  const local = [proj("a")];
  const orgs = ["acme"];
  it("is reading until this exact request is answered", () => {
    expect(remoteState(true, false, local, null, null)).toBe("reading");
    expect(remoteState(true, false, local, orgs, null)).toBe("reading");
    expect(remoteState(true, false, local, orgs, { of: askedOf([proj("other")]), orgs, failed: false })).toBe("reading");
    expect(remoteState(true, false, local, orgs, { of: askedOf([...local]), orgs, failed: false })).toBeUndefined();
    expect(remoteState(true, false, local, orgs, { of: askedOf([...local]), orgs, failed: true })).toBe("failed");
  });
  it("is asked for in a pause only by a click", () => {
    expect(byOwner({ clicks: 0, orgs }, 0, orgs)).toBe(false);
    expect(byOwner({ clicks: 0, orgs: [] }, 0, orgs)).toBe(true);
    expect(byOwner({ clicks: 1, orgs }, 1, orgs)).toBe(false);
    expect(byOwner({ clicks: 1, orgs }, 2, orgs)).toBe(true);
    expect(byOwner({ clicks: 1, orgs }, 1, [...orgs, "other"])).toBe(true);
  });
  it("has nothing to wait for when nothing is asked", () => {
    expect(remoteState(false, false, local, orgs, null)).toBeUndefined();
    expect(remoteState(true, false, local, [], null)).toBeUndefined();
    expect(remoteState(true, true, local, orgs, null)).toBeUndefined();
    expect(remoteState(true, false, [], orgs, null)).toBeUndefined();
  });
});
