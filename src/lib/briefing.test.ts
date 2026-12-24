import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { MovedList, StuckList, WhatIsStuck, WhatMoved } from "../components/Briefing";
import { askedFor, movedGap, movedText, perBin, stampOf, stuck, stuckGaps, type BriefChange, type Moved } from "./briefing";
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
const note = (github: GithubLook | null, o: Partial<Note> = {}): Note => ({ error: null, readAt: 1, githubAt: NOW - 60_000, githubError: null, github, ...o });
const change = (n: number, o: Partial<BriefChange> = {}): BriefChange => ({ sha: `s${n}`, title: `Secret change ${n}`, when: NOW / 1000 - n, how: { kind: "pull", number: n, base: null }, attention: [], verdict: null, ...o });
const moved = (name: string, changes: BriefChange[], o: Partial<Moved> = {}): Moved => ({ path: `/r/${name}`, changes, total: changes.length, flagged: 0, readTo: NOW / 1000 - 3600, whole: true, current: true, error: null, ...o });
const jobs = (...states: string[]): Work => ({
  generation: 1, sessions: { found: null, error: null, readAt: 1 },
  runner: { found: { list: states.map((state, id) => ({ path: null, id, repository: "o/other", itemId: "", state, pr: null, updatedAt: 0 })), truncated: false }, error: null, readAt: 1 },
});

describe("what moved", () => {
  it("is asked for projects on GitHub, with the newest commit there", () => {
    const all = [project("a"), project("b", { gh: "no-remote" }), project("c")];
    expect(askedFor(all, { "/r/a": note(look()) }, NOW)).toEqual([{ path: "/r/a", head: "h" }, { path: "/r/c", head: null }]);
  });
  it("does not take the newest commit from a look that failed, was cut short or is old", () => {
    const head = (n: Note) => askedFor([project("a")], { "/r/a": n }, NOW)[0].head;
    expect(head(note(look(), { githubError: "x" }))).toBeNull();
    expect(head(note(look({ whole: false })))).toBeNull();
    expect(head(note(look(), { githubAt: NOW - 5 * 3_600_000 }))).toBeNull();
  });
  it("asks again for another period, a new head, something saved and a new hour, and not otherwise", () => {
    const a = { path: "/r/a", head: "h" };
    const n = { "/r/a": note(look()) };
    const first = stampOf(a, n, 7, NOW);
    expect(stampOf(a, n, 7, NOW + 60_000)).toBe(first);
    const others = [stampOf(a, n, 1, NOW), stampOf({ ...a, head: "i" }, n, 7, NOW), stampOf(a, { "/r/a": note(look(), { recordedAt: 5 }) }, 7, NOW), stampOf(a, n, 7, NOW + 3_600_000)];
    for (const o of others) expect(o).not.toBe(first);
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

  const base = { notes: {}, work: null, useGh: true, scanning: false, unread: 0, outside: 0, onOpen: () => {}, days: 7, onDays: () => {}, error: null, now: NOW };
  const draw = (projects: Project[], list: Moved[], o: object = {}) => renderToStaticMarkup(createElement(WhatMoved, { ...base, projects, moved: list, asked: list.length, hidePrivate: true, ...o }));
  it("claims that nothing landed only when everything was read", () => {
    expect(draw([project("a")], [moved("a", [])])).toContain("Nothing landed in this period.");
    expect(draw([project("a")], [moved("a", [], { readTo: null })])).toContain("Nothing landed in what was read.");
    expect(draw([project("a")], [moved("a", [])], { unread: 1 })).toContain("in what was read.");
    expect(draw([project("a"), project("b")], [moved("a", [])], { asked: 2 })).toContain("Reading the saved records");
    expect(draw([project("a")], [], { error: "/x" })).toContain("could not be read");
    expect(draw([], [])).toContain("No project is on GitHub");
    expect(draw([], [], { scanning: true })).toContain("Reading projects");
    expect(draw([], [], { unread: 1 })).not.toContain("No project");
    const outside = draw([project("a")], [moved("a", [])], { outside: 2 });
    expect(outside).toContain("in what was read.");
    expect(outside).toContain("2 repositories not checked out are not in this.");
  });
  it("hides the titles of private projects", () => {
    const secret = project("a", { manifest: { state: "absent" } });
    const list = (p: Project, hidePrivate: boolean) => renderToStaticMarkup(createElement(MovedList, { moved: [moved("a", [change(1)])], projects: [p], hidePrivate, now: NOW, onOpen: () => {} }));
    expect(list(secret, true)).not.toContain("Secret");
    expect(list(secret, false)).toContain("Secret change 1");
    expect(list(project("a"), true)).toContain("Secret change 1");
    expect(draw([project("a")], [moved("a", [change(1)])], { hidePrivate: false })).not.toContain("Secret");
  });
  it("draws one column for each day, with the changes one click away", () => {
    const html = draw([project("a")], [moved("a", [change(1)], { times: [NOW / 1000 - 60, NOW / 1000 - 61, NOW / 1000 - 2 * 86_400] })]);
    expect(html.match(/class="column/g)).toHaveLength(2);
    expect(html).toContain("See changes");
    // an app that is older than its records still says how many landed
    expect(draw([project("a")], [moved("a", [change(1)])])).toContain("1 change landed");
    expect(draw([project("a")], [moved("a", [])])).not.toContain("See changes");
  });
  it("counts by the hour for one day and by the day for longer, and keeps the empty ones", () => {
    const secs = NOW / 1000;
    const day = perBin([secs, secs - 60, secs - 3 * 3600], 1, NOW);
    expect(day).toHaveLength(25);
    expect(day.reduce((n, b) => n + b.count, 0)).toBe(3);
    const week = perBin([secs, secs - 86_400, secs - 30 * 86_400], 7, NOW);
    expect(week).toHaveLength(8);
    expect(week.map((b) => b.count).slice(-2)).toEqual([1, 1]);
    // what is older than the period is in no column
    expect(week.reduce((n, b) => n + b.count, 0)).toBe(2);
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
    expect(texts([project("a", { items, lastCommitTs: NOW / 1000 - 20 * 86_400 })])).toEqual(["Quiet: 2 items in progress, and no work seen for 20 days"]);
    const old = project("a", { items, lastCommitTs: NOW / 1000 - 20 * 86_400 });
    expect(stuck([old], {}, null, true, NOW, { "/r/a": NOW / 1000 - 86_400 })).toEqual([]);
    expect(texts([{ ...old, branches: [{ lastCommitTs: NOW / 1000 - 3600 }] } as unknown as Project])).toEqual([]);
    expect(texts([project("a", { items })])).toEqual([]);
  });
  it("lists stopped jobs, but not those that wait for a decision, and others only on the whole of Home", () => {
    expect(texts([], {}, jobs("parked", "needs decision", "building", "failed"))).toHaveLength(2);
    expect(texts([], {}, jobs("parked"), false)).toEqual([]);
  });
  it("says what could hide something", () => {
    const read = jobs();
    const gaps = (o: { p?: object; n?: Record<string, Note>; w?: Work | null; gh?: boolean; desktop?: boolean } = {}) =>
      stuckGaps([project("a", o.p)], o.n ?? { "/r/a": note(look()) }, o.w === undefined ? read : o.w, o.gh ?? true, o.desktop ?? true);
    expect(gaps()).toEqual([]);
    expect(gaps({ n: {} })[0]).toContain("not read in full for 1 project.");
    expect(gaps({ gh: false })[0]).toContain("GitHub PRs is off");
    expect(gaps({ p: { gh: "no-remote" } })).toEqual([]);
    expect(gaps({ n: { "/r/a": note(look(), { error: "x" }) } })[0]).toContain("1 project could not be read again");
    expect(gaps({ w: null })[0]).toContain("jobs were not read yet");
    expect(gaps({ w: null, desktop: false })).toEqual([]);
    expect(gaps({ w: { ...read, runner: { ...read.runner, readAt: null } } })[0]).toContain("not read yet");
    expect(gaps({ w: { ...read, runner: { ...read.runner, error: "x" } } })[0]).toContain("could not be read");
    expect(gaps({ w: { ...read, runner: { ...read.runner, found: { list: [], truncated: true } } } })[0]).toContain("older jobs");
  });
  it("claims nothing is stuck only when everything was read, and masks titles", () => {
    const draw = (p: Project | null, n: Record<string, Note>, o: object = {}) => renderToStaticMarkup(createElement(WhatIsStuck, { projects: p ? [p] : [], notes: n, work: jobs(), useGh: true, hidePrivate: true, scanning: false, unread: 0, outside: 0, ...o, onOpen: () => {}, now: NOW }));
    expect(draw(project("a"), { "/r/a": note(look()) })).toContain("Nothing is stuck.");
    expect(draw(null, {}, { scanning: true })).not.toContain("Nothing is stuck");
    expect(draw(project("a"), { "/r/a": note(look()) }, { work: null })).toContain("Nothing is stuck in what was read.");
    expect(draw(project("a"), { "/r/a": note(look()) }, { outside: 1 })).toContain("1 repository not checked out is not in this.");
    expect(draw(project("a"), {})).toContain("Nothing is stuck in what was read.");
    const secret = project("a", { manifest: { state: "absent" }, prs: [pr(1, 9)] });
    expect(draw(secret, {})).toContain('aria-label="Quiet pull requests: 1. Show the list"');
    const list = renderToStaticMarkup(createElement(StuckList, { rows: stuck([secret], {}, null, true, NOW), hidePrivate: true, onOpen: () => {} }));
    expect(list).toContain("PR #1, not touched");
    expect(list + draw(secret, {})).not.toContain("Secret");
  });
});

describe("days where the clocks skip midnight", () => {
  it("still start at midnight", () => {
    vi.stubEnv("TZ", "America/Santiago");
    try {
      const starts = perBin([], 30, Date.parse("2026-09-20T15:00:00Z")).map((b) => new Date(b.from));
      expect(starts.some((d) => d.getMonth() === 8 && d.getTimezoneOffset() === 180)).toBe(true);
      expect(starts.filter((d) => d.getHours() !== 0).length).toBeLessThanOrEqual(1);
      // half an hour into the day after, that day has its column
      expect(new Date(perBin([], 7, Date.parse("2026-09-07T03:30:00Z")).at(-1)!.from).getDate()).toBe(7);
    } finally { vi.unstubAllEnvs(); }
  });
});
