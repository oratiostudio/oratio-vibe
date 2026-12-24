// The briefing on Home: what moved and what is stuck, from facts the app already has. No AI, and nothing is asked for it.
import { agoText } from "./cache";
import { pullChecks } from "./checks";
import { stateMark } from "./live";
import { isPrivate } from "./org";
import type { LandedAttention, LandedHow, Project } from "./types";
import type { Note } from "./watch";
import { jobsOf, jobText, type Work } from "./work";

export interface BriefChange { sha: string; title: string; when: number; how: LandedHow; attention: LandedAttention[]; verdict: "pass" | "fail" | null }
export interface Moved {
  path: string; changes: BriefChange[]; total: number; flagged: number; /** When each counted change landed, in seconds. */ times?: number[];
  /** In seconds. Null: GitHub was never read for it. */ readTo: number | null;
  /** When the newest saved change landed, also before the period. In seconds. */ newest?: number | null;
  whole: boolean; current: boolean; error: string | null;
}

export const PERIODS = [{ days: 1, label: "Last 24 hours" }, { days: 7, label: "Last 7 days" }, { days: 30, label: "Last 30 days" }];
export const FIRST_PERIOD = 7;
const KEY = "pe.briefing.days";
export const loadDays = (): number => {
  try { const n = Number(localStorage.getItem(KEY)); return PERIODS.some((p) => p.days === n) ? n : FIRST_PERIOD; } catch { return FIRST_PERIOD; }
};
export const saveDays = (days: number) => { try { localStorage.setItem(KEY, String(days)); } catch { /* the choice holds until the page is left */ } };

/** A look at GitHub older than this does not say what the newest commit is now. Quiet projects are asked every hour at most. */
const LOOK_MS = 2 * 3_600_000;
const freshHead = (note: Note | undefined, now: number): string | null =>
  note?.github?.whole && !note.githubError && now - (note.githubAt ?? 0) < LOOK_MS ? note.github.branchHead : null;

export interface Asked { path: string; /** The newest commit on GitHub, only from a look that succeeded and is recent. */ head: string | null }
/** Of what the saved record is asked. */
export const askedFor = (projects: Project[], notes: Record<string, Note>, now: number): Asked[] =>
  projects.filter((p) => p.git && p.gh !== "no-remote").map((p) => ({ path: p.path, head: freshHead(notes[p.path], now) }));

/** What an answer depends on. It is asked again when this changes: another period, something saved, a new head, a new hour. */
export const stampOf = (a: Asked, notes: Record<string, Note>, days: number, now: number): string =>
  JSON.stringify([days, a.head, notes[a.path]?.recordedAt ?? 0, Math.floor(now / 3_600_000)]);

const n = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** "3 changes landed, 1 needs a look". */
export const movedText = (m: Moved): string => `${n(m.total, "change")} landed${m.flagged ? `, ${m.flagged} ${m.flagged === 1 ? "needs" : "need"} a look` : ""}`;

/** Why the list of a project may lack something. "" when it holds everything since the start of the period. */
export function movedGap(m: Moved, now: number, masked: boolean): string {
  if (m.error) return `Its saved record could not be read${masked ? "" : ` (${m.error})`}.`;
  if (m.readTo === null) return "What landed was not read yet.";
  const upTo = m.current ? "" : `Read up to ${agoText(m.readTo * 1000, Math.max(now, m.readTo * 1000)).replace(/^updated /, "")}; what landed later may be missing.`;
  return [m.whole ? "" : "Part of this period was not read.", upTo].filter(Boolean).join(" ");
}

export type StuckKind = "checks" | "job" | "pull" | "work";
export interface Stuck { kind: StuckKind; /** The default branch itself. */ branch?: boolean; path: string | null; project: string; private: boolean; glyph: string; label: string; tone: "danger" | "attention"; text: string; /** Shown in place of `text` when that is private. */ hidden: string }

const DAY = 86_400_000;
/** A pull request nobody touched for this long. */
export const QUIET_DAYS = 7;
/** Work marked in progress in a project where nothing was seen to happen for this long. */
export const IDLE_DAYS = 14;
const STOPPED = new Set(["parked", "failed", "blocked"]);

/** The newest work seen in a project, in seconds: on any local branch, landed on GitHub, or on an open pull request. */
export const lastWork = (p: Project, landed: number | null | undefined): number =>
  Math.max(p.lastCommitTs, landed ?? 0, ...(p.branches ?? []).map((b) => b.lastCommitTs), ...p.prs.map((x) => Date.parse(x.updatedAt) / 1000 || 0));

/** What does not move by itself. What waits for a decision or is marked blocked is under "Needs you", and not repeated. `landed`: when the newest saved change of a project landed. */
export function stuck(projects: Project[], notes: Record<string, Note>, work: Work | null, everything: boolean, now: number, landed: Record<string, number | null | undefined> = {}): Stuck[] {
  const red: Stuck[] = [], still: Stuck[] = [];
  const at = new Map(projects.map((p) => [p.path, p]));
  for (const p of projects) {
    const look = notes[p.path]?.github;
    const row = (to: Stuck[], kind: StuckKind, glyph: string, label: string, tone: Stuck["tone"], text: string, hidden = text, branch = false) =>
      to.push({ kind, branch, path: p.path, project: p.name, private: isPrivate(p), glyph, label, tone, text, hidden });
    if (look?.branch === "failed") row(red, "checks", "✕", "Checks failed", "danger", "The default branch", "The default branch", true);
    for (const pr of p.prs) {
      const idle = Math.floor((now - Date.parse(pr.updatedAt)) / DAY);
      if (pullChecks(look, pr.number) === "failed") row(red, "checks", "✕", "Checks failed", "danger", `PR #${pr.number} ${pr.title}`, `PR #${pr.number}`);
      else if (idle >= QUIET_DAYS) row(still, "pull", "◌", "Quiet", "attention", `PR #${pr.number} ${pr.title}, not touched for ${idle} days`, `PR #${pr.number}, not touched for ${idle} days`);
    }
    const last = lastWork(p, landed[p.path]);
    const idle = Math.floor((now / 1000 - last) / 86_400);
    const doing = p.items.filter((i) => i.state === "partial").length;
    if (doing && last > 0 && idle >= IDLE_DAYS) row(still, "work", "◌", "Quiet", "attention", `${n(doing, "item")} in progress, and no work seen for ${idle} days`);
  }
  for (const j of jobsOf(work)) {
    const p = j.path === null ? undefined : at.get(j.path);
    if (!STOPPED.has(j.state) || (!p && !(everything && j.path === null))) continue;
    const text = `${jobText(j)}: ${stateMark(j.state).word.toLowerCase()}`;
    red.push({ kind: "job", path: p?.path ?? null, project: p?.name ?? j.repository, private: !p || isPrivate(p), glyph: "!", label: "Job stopped", tone: "danger", text, hidden: text });
  }
  return [...red, ...still];
}

/** What could hide something that is stuck. */
export function stuckGaps(projects: Project[], notes: Record<string, Note>, work: Work | null, useGh: boolean, desktop: boolean): string[] {
  const online = projects.filter((p) => p.git && p.gh !== "no-remote");
  const unread = online.filter((p) => p.gh !== "ok" || !notes[p.path]?.github?.whole || notes[p.path]?.githubError).length;
  const old = projects.filter((p) => notes[p.path]?.error).length;
  const runner = work?.runner;
  return [
    ...(old ? [`${n(old, "project")} could not be read again, so what is shown of ${old === 1 ? "it" : "them"} is older.`] : []),
    ...(!useGh ? (online.length ? ["GitHub PRs is off, so pull requests and checks are not in this."] : []) : unread ? [`Pull requests or checks were not read in full for ${n(unread, "project")}.`] : []),
    ...(runner?.error ? ["The lead runner's jobs could not be read."] : desktop && !runner?.readAt ? ["The lead runner's jobs were not read yet."] : []),
    ...(runner?.found?.truncated ? ["The runner left out older jobs."] : []),
  ];
}

export const outsideText = (count: number): string => `${n(count, "repository", "repositories")} not checked out ${count === 1 ? "is" : "are"} not in this.`;

export interface Bin { /** In milliseconds. */ from: number; count: number; label: string }
/** Changes per hour for one day, and per calendar day for a longer period, with the empty ones. The first day is only partly in the period. */
export function perBin(times: number[], days: number, now: number): Bin[] {
  const start = new Date(now - days * DAY);
  const hourly = days === 1;
  if (hourly) start.setMinutes(0, 0, 0); else start.setHours(0, 0, 0, 0);
  const bins: Bin[] = [];
  const next = (at: Date) => {
    if (hourly) return at.setTime(at.getTime() + 3_600_000);
    at.setDate(at.getDate() + 1);
    // where the clocks skip midnight, the days after it would keep the later start
    return at.setHours(0, 0, 0, 0);
  };
  for (const at = start; at.getTime() <= now; next(at)) {
    bins.push({ from: at.getTime(), count: 0, label: hourly ? at.toLocaleString([], { weekday: "short", hour: "numeric", minute: "2-digit" }) : at.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" }) });
  }
  for (const t of times) {
    let i = bins.length - 1;
    while (i >= 0 && bins[i].from > t * 1000) i--;
    if (i >= 0) bins[i].count++;
  }
  return bins;
}
