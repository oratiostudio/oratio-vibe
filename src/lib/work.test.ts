import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FlightList } from "../components/HomePanels";
import { NeedList, NeedsYou } from "../components/NeedsYou";
import { Sessions } from "../components/RunView";
import { homeNeeds, needCount } from "./needs";
import type { Project, Session } from "./types";
import { NOTHING, take, type Action } from "./watch";
import { atWork, unknownSessions, workBadges, workNotes, workRead, type RunnerJob, type Work } from "./work";

const proj = (name: string, pub = false) => ({
  path: `/r/${name}`, name, items: [], prs: [], branches: [], tracked: [], queue: { ready: [], onHold: [] }, gh: "ok", remote: null, git: true,
  manifest: pub ? { state: "valid", value: { schema: 1, org: null, visibility: "public", trackers: [], links: [] } } : { state: "absent" },
}) as unknown as Project;
const session = (name: string, status: Session["status"], o: Partial<Session> = {}): Session =>
  ({ path: `/r/${name}`, branch: "claude/llama", pid: 1, name: "feed the llama", startedAtMs: 0, status, waitingFor: null, ...o });
const job = (state: string, o: Partial<RunnerJob> = {}): RunnerJob => ({ path: "/r/vault", id: 7, repository: "o/llama", itemId: "i1", state, pr: 12, updatedAt: 0, ...o });
const none = { busy: 0, waiting: 0, idle: 0, unknown: 0 };
const work = (list: Session[] | null, jobs: RunnerJob[] | null = null, o: { elsewhere?: object; sessions?: object; runner?: object } = {}): Work => ({
  generation: 1,
  sessions: { found: list && { list, elsewhere: { ...none, ...o.elsewhere } }, error: null, readAt: 0, ...o.sessions },
  runner: { found: jobs && { list: jobs, truncated: false }, error: null, readAt: 0, ...o.runner },
});
const vault = proj("vault"), web = proj("web", true);

describe("sessions and runner jobs on Home", () => {
  const needs = (w: Work, hidePrivate: boolean, projects = [vault, web]) =>
    renderToStaticMarkup(createElement(NeedList, { needs: homeNeeds(projects, w), hidePrivate, onOpen: () => {} }));
  const running = (w: Work, hidePrivate: boolean) =>
    renderToStaticMarkup(createElement(FlightList, { rows: atWork(w, [vault, web], true), hidePrivate, onOpen: () => {} }));

  it("counts a waiting session and a job that needs a decision, and nothing else", () => {
    const w = work(
      [session("vault", "waiting", { waitingFor: "llama approval" }), session("vault", "busy"), session("web", "idle"), session("web", "unknown")],
      [job("needs decision"), job("blocked"), job("building")], { elsewhere: { waiting: 2, busy: 3 } });
    const n = homeNeeds([vault, web], w);
    expect([n.sessions.length, n.jobs.length, needCount(n)]).toEqual([3, 1, 4]);
    expect(homeNeeds([vault, web])).toMatchObject({ sessions: [], jobs: [] });
  });
  it("says that a job is a job, and masks names, reasons and repositories", () => {
    const w = work([session("vault", "waiting", { waitingFor: "llama approval" })], [job("needs decision", { path: null }), job("building", { path: null })], { elsewhere: { waiting: 1 } });
    expect(needs(w, false)).toMatch(/feed the llama.*llama approval/s);
    expect(needs(w, true)).not.toContain("llama");
    for (const t of ["Private session", "Runner job 7, PR #12", "Private repository", "A session outside these projects"]) expect(needs(w, true)).toContain(t);
    expect(running(w, false)).toContain("o/llama");
    expect(running(w, true)).not.toContain("llama");
    expect(running(w, true)).toContain("Runner job 7, PR #12: building");
  });
  it("shows a public project's session in full", () => {
    expect(needs(work([session("web", "waiting")]), true)).toContain("feed the llama");
  });
  it("lists work and idle sessions, and leaves out what waits or stopped", () => {
    const rows = atWork(work([session("web", "busy"), session("web", "idle"), session("web", "waiting"), session("web", "unknown")], [job("in review"), job("queued"), job("parked"), job("failed"), job("merged")]), [web, vault], true);
    expect(rows.map((r) => [r.kind, r.known, !!r.idle])).toEqual([["session", true, false], ["session", true, true], ["session", false, false], ["job", true, false], ["job", true, false]]);
    const idle = running(work([session("web", "idle")]), false);
    expect(idle).toContain("finished or idle, still open");
    expect(idle).not.toContain("· working");
    expect(running(work([session("vault", "idle")]), true)).not.toContain("llama");
    expect(running(work([session("web", "unknown")]), false)).toContain("State unknown");
    expect(running(work([session("web", "unknown")]), false)).not.toContain("working");
  });
  it("keeps to the selection", () => {
    const w = work([session("vault", "busy")], [job("building", { path: null })], { elsewhere: { busy: 1 } });
    expect(atWork(w, [web], false)).toEqual([]);
    expect(workNotes(w, true, false, 0)).toEqual([]);
  });
});

describe("a project's card", () => {
  it("has numbers and states only", () => {
    const w = work([session("vault", "waiting", { waitingFor: "llama" }), session("vault", "busy"), session("vault", "busy"), session("web", "idle")], [job("needs decision"), job("building")]);
    expect(workBadges(w, "/r/vault", 0).map((b) => b.text)).toEqual(["1 session waiting for you", "1 runner job needs your decision", "2 sessions working", "1 runner job under way"]);
    expect(workBadges(w, "/r/web", 0)).toMatchObject([{ text: "1 session finished or idle", variant: "secondary" }]);
    expect(workBadges(w, "/r/other", 0)).toEqual([]);
    expect(workBadges(null, "/r/vault", 0)).toEqual([]);
  });
});

describe("Hand to agent's sessions", () => {
  const box = (w: Work | null, masked = false) => renderToStaticMarkup(createElement(Sessions, { path: "/r/vault", work: w, masked }));
  it("lists this project's only, with the branch", () => {
    const html = box(work([session("vault", "busy"), session("web", "busy", { name: "elsewhere" })]));
    expect(html).toContain("feed the llama");
    expect(html).toContain("claude/llama");
    expect(html).not.toContain("elsewhere");
    expect(box(work([session("vault", "busy")]), true)).not.toContain("llama");
  });
  it("tells none, not installed and not read apart", () => {
    expect(box(work([]))).toContain("No Claude Code sessions are running");
    expect(box(work(null))).toContain("Claude Code was not found");
    expect(box(null)).toContain("only in the desktop app");
  });
  it("keeps the list with its age after a failed read, and masks why", () => {
    const w = work([session("vault", "busy")], null, { sessions: { error: "no llama", readAt: Date.now() - 5 * 60_000 } });
    expect(box(w)).toMatch(/no llama.*updated 5 min ago.*feed the llama/s);
    expect(box(w, true)).not.toContain("llama");
    expect(box(w, true)).toContain("Could not read the sessions");
  });
});

describe("what is not known", () => {
  it("marks a card's numbers that could not be read again with their age", () => {
    const w = work([session("vault", "waiting")], [job("building")], { sessions: { error: "x" } });
    expect(workBadges(w, "/r/vault", 5 * 60_000)).toMatchObject([{ text: "1 session waiting for you (updated 5 min ago)", variant: "secondary" }, { text: "1 runner job under way", variant: "accent" }]);
  });
  it("counts sessions in an unknown state, which may wait", () => {
    const w = work([session("vault", "unknown"), session("web", "busy")], null, { elsewhere: { unknown: 1 } });
    expect([unknownSessions(w), unknownSessions(w, new Set(["/r/vault"])), unknownSessions(w, new Set(["/r/web"])), unknownSessions(null)]).toEqual([2, 1, 0, 0]);
    const html = renderToStaticMarkup(createElement(NeedsYou, { needs: homeNeeds([vault, web], w), projects: [vault, web], work: w, reading: 0, failed: 0, useGh: true, hidePrivate: false, onOpen: () => {} }));
    expect(html).toContain("2 sessions are in a state the app does not know, and may wait for you.");
  });
  it("names a project that is not read yet by its folder, also on Windows", () => {
    const w = work([session("x", "waiting", { path: "\\\\?\\C:\\Users\\me\\code\\app" })]);
    expect(homeNeeds([], w).sessions[0]).toMatchObject({ project: "app", private: true });
  });
  it("is a quiet line, and no warning, without Claude Code or a runner", () => {
    const lines = workNotes(work(null), true, true, 0);
    expect(lines).toEqual(["Claude Code was not found on this computer, so there are no sessions to list.", "The lead runner is not running."]);
    expect(workRead(work(null))).toBe(true);
  });
  it("says what failed, and how old what is shown is", () => {
    const never = work(null, null, { sessions: { error: "x", readAt: null } });
    expect(workNotes(never, true, true, 0)[0]).toBe("⚠ Claude Code sessions could not be read.");
    const old = work([], null, { sessions: { error: "x", readAt: 0 } });
    expect(workNotes(old, true, true, 5 * 60_000)[0]).toContain("updated 5 min ago");
    expect([workRead(null), workRead(never), workRead(old)]).toEqual([false, false, false]);
    expect(workNotes(null, true, true, 0)).toEqual(["Sessions are not read yet."]);
  });
  it("counts sessions outside the projects without a name", () => {
    expect(workNotes(work([], [], { elsewhere: { busy: 2, unknown: 1 } }), true, true, 0)).toEqual(["2 sessions are working outside these projects.", "1 session outside these projects: state unknown."]);
  });
});

describe("what the watcher sends about work", () => {
  it("is kept for the folder it is about", () => {
    const list = (generation: number, root: string): Action => ({ kind: "list", generation, root, useGh: true, found: [], error: null, githubWait: null, paused: false, searching: true });
    const s = take(take(NOTHING, list(2, "/w")), { kind: "work", ...work([]), generation: 2 });
    expect(s.work?.sessions.found?.list).toEqual([]);
    expect(take(s, { kind: "work", ...work(null), generation: 1 })).toBe(s);
    expect(take(s, list(3, "/v")).work).toBeNull();
    expect(take(s, { kind: "scan", root: "/v" }).work).toBeNull();
  });
});
