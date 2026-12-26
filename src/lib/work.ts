// Who works on the projects right now, as the watcher reads it: Claude Code sessions and the lead runner's jobs.
import { agoText } from "./cache";
import { stateMark } from "./live";
import type { FlightRow } from "../components/HomePanels";
import type { Project, Session } from "./types";

interface Read<T> {
  /** Null when there is nothing to ask: Claude Code is not installed, or no runner is running. */
  found: T | null;
  error: string | null;
  /** Null when it never was read: then nothing is known. */
  readAt: number | null;
}
export interface RunnerJob { path: string | null; id: number; repository: string; itemId: string; state: string; pr: number | null; updatedAt: number; /** The state a stopped job was in before it stopped. */ stoppedAt?: string | null }
export interface Work {
  generation: number;
  sessions: Read<{ list: Session[]; elsewhere: Record<Session["status"], number> }>;
  runner: Read<{ list: RunnerJob[]; truncated: boolean }>;
}

const ACTIVE = new Set(["launching", "building", "PR open", "checks running", "in review", "merged"]);
const DECIDE = "needs decision";

export const sessionsOf = (w: Work | null | undefined, path: string): Session[] => w?.sessions.found?.list.filter((s) => s.path === path) ?? [];
export const jobsOf = (w: Work | null | undefined): RunnerJob[] => w?.runner.found?.list ?? [];
export const waitsForDecision = (j: RunnerJob): boolean => j.state === DECIDE;
export const jobText = (j: RunnerJob): string => `Runner job ${j.id}${j.pr ? `, PR #${j.pr}` : ""}`;

/** Both were read, and nothing went wrong since. */
export const workRead = (w: Work | null | undefined): boolean =>
  !!w && [w.sessions, w.runner].every((r) => r.readAt !== null && !r.error);

const n = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export interface Badge { text: string; variant: "attention" | "accent" | "secondary"; glyph: string }

/** Sessions in a state the app does not know: one of them may wait for the owner. `paths` narrows it to a selection. */
export function unknownSessions(w: Work | null | undefined, paths?: Set<string>): number {
  const found = w?.sessions.found;
  return (found?.list.filter((s) => s.status === "unknown" && (!paths || paths.has(s.path))).length ?? 0) + (paths ? 0 : found?.elsewhere.unknown ?? 0);
}

/** For a project's card. What could not be read again is marked with its age. Numbers and states only: a session's name can quote private work. */
export function workBadges(w: Work | null | undefined, path: string, now: number): Badge[] {
  const sessions = sessionsOf(w, path);
  const count = (s: Session["status"]) => sessions.filter((x) => x.status === s).length;
  const jobs = jobsOf(w).filter((j) => j.path === path);
  const decide = jobs.filter(waitsForDecision).length, active = jobs.filter((j) => ACTIVE.has(j.state)).length;
  const old = (r: Read<unknown> | undefined) => (r?.error && r.readAt !== null ? agoText(r.readAt, Math.max(now, r.readAt)) : null);
  const ages = { s: old(w?.sessions), j: old(w?.runner) };
  const all: [number, Badge, "s" | "j"][] = [
    [count("waiting"), { text: n(count("waiting"), "session waiting for you", "sessions waiting for you"), variant: "attention", glyph: "✋" }, "s"],
    [decide, { text: n(decide, "runner job needs your decision", "runner jobs need your decision"), variant: "attention", glyph: "!" }, "j"],
    [count("busy"), { text: n(count("busy"), "session working", "sessions working"), variant: "accent", glyph: "▶" }, "s"],
    [active, { text: n(active, "runner job under way", "runner jobs under way"), variant: "accent", glyph: "▶" }, "j"],
    [count("idle"), { text: n(count("idle"), "session finished or idle", "sessions finished or idle"), variant: "secondary", glyph: "○" }, "s"],
    [count("unknown"), { text: n(count("unknown"), "session, state unknown", "sessions, state unknown"), variant: "secondary", glyph: "?" }, "s"],
  ];
  return all.flatMap(([k, b, from]) => (!k ? [] : ages[from] ? [{ ...b, text: `${b.text} (${ages[from]})`, variant: "secondary" as const }] : [b]));
}

/** For "Running now": every open session but those that wait for the owner, which "Needs you" has, and runner jobs under way. */
export function atWork(w: Work | null | undefined, projects: Project[], everything: boolean): FlightRow[] {
  const at = new Map(projects.map((p) => [p.path, p]));
  const sessions = (w?.sessions.found?.list ?? []).flatMap((s): FlightRow[] => {
    const p = at.get(s.path);
    if (!p || s.status === "waiting") return [];
    return [{ p, kind: "session", known: s.status !== "unknown", idle: s.status === "idle", text: s.name || "Unnamed session", hidden: "Private session" }];
  });
  const jobs = jobsOf(w).flatMap((j): FlightRow[] => {
    const p = j.path === null ? undefined : at.get(j.path);
    if (!ACTIVE.has(j.state) || (!p && !(everything && j.path === null))) return [];
    return [{ p, repository: j.repository, kind: "job", known: true, text: `${jobText(j)}: ${stateMark(j.state).word.toLowerCase()}` }];
  });
  return [...sessions, ...jobs];
}

/** Quiet lines on what is not in the list, and why. `desktop` is false in a browser, which has no watcher. */
export function workNotes(w: Work | null | undefined, desktop: boolean, everything: boolean, now: number): string[] {
  if (!desktop) return ["Sessions are listed only in the desktop app."];
  if (!w) return ["Sessions are not read yet."];
  const failed = (what: string, r: Read<unknown>) => (r.error ? [`⚠ ${what} could not be read.${r.readAt === null ? "" : ` What is shown is from before (${agoText(r.readAt, Math.max(now, r.readAt))}).`}`] : []);
  const none = (what: string, r: Read<unknown>) => (!r.error && r.readAt !== null && !r.found ? [what] : []);
  const out = w.sessions.found?.elsewhere;
  return [
    ...none("Claude Code was not found on this computer, so there are no sessions to list.", w.sessions),
    ...failed("Claude Code sessions", w.sessions),
    ...(everything && out?.busy ? [`${n(out.busy, "session is", "sessions are")} working outside these projects.`] : []),
    ...(everything && out?.unknown ? [`${n(out.unknown, "session", "sessions")} outside these projects: state unknown.`] : []),
    ...none("The lead runner is not running.", w.runner),
    ...failed("The lead runner's jobs", w.runner),
    ...(w.runner.found?.truncated ? ["The runner left out older jobs."] : []),
  ];
}
