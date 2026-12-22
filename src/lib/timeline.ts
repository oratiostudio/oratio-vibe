import type { Counts, Timeline, TimelineItem, TimelinePoint } from "./types";
import { AGENT_NAMES, sourceNote } from "./agents";
import { shown } from "./org";

/** The day in UTC, the way the points are grouped. */
export const day = (ts: number) => new Date(ts * 1000).toISOString().slice(0, 10);

export const DAY_SECS = 86400;
const WEEK_SECS = 7 * DAY_SECS;
/** The weekly charts show at most this many weeks. */
export const MAX_WEEKS = 26;

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/** A short UTC date for an axis. */
export const shortDay = (ts: number) => `${new Date(ts * 1000).getUTCDate()} ${MONTHS[new Date(ts * 1000).getUTCMonth()]}`;

export const total = (c: Counts) => c.done + c.partial + c.todo + c.blocked;
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const signed = (n: number, one: string, many = `${one}s`) => `${n > 0 ? "+" : "-"}${plural(Math.abs(n), one, many)}`;

export function pointLabel(p: TimelinePoint): string {
  return `${day(p.ts)}: ${p.percent}% done, ${p.counts.done} of ${total(p.counts)} items finished`;
}

export const statusLabel = (p: TimelinePoint) =>
  `${day(p.ts)}: ${p.counts.done} done, ${p.counts.partial} partly done, ${p.counts.todo} to do, ${p.counts.blocked} blocked`;

/** What differs from the row before, in words. */
export function changeText(p: TimelinePoint, before: TimelinePoint | undefined): string {
  if (!before) return "First day read";
  const parts = [
    p.counts.done !== before.counts.done && `${signed(p.counts.done - before.counts.done, "done", "done")}`,
    p.counts.partial !== before.counts.partial && signed(p.counts.partial - before.counts.partial, "partly done", "partly done"),
    p.counts.todo !== before.counts.todo && signed(p.counts.todo - before.counts.todo, "to do", "to do"),
    total(p.counts) !== total(before.counts) && signed(total(p.counts) - total(before.counts), "item"),
    p.counts.blocked !== before.counts.blocked && signed(p.counts.blocked - before.counts.blocked, "blocked", "blocked"),
    p.percent !== before.percent && signed(p.percent - before.percent, "point"),
  ].filter(Boolean);
  return parts.join(", ") || "No change in these figures";
}

/** How percent done moved over the last 7 days, or since the first day when the history is younger. */
export function percentChange(points: TimelinePoint[], now: number): string {
  const last = points[points.length - 1];
  const weekAgo = [...points].reverse().find((p) => p.ts <= now - WEEK_SECS);
  const base = weekAgo ?? points[0];
  if (!base || (!weekAgo && points.length < 2)) return "No earlier day to compare";
  const diff = last.percent - base.percent;
  const since = weekAgo ? "in 7 days" : `since ${day(base.ts)}`;
  return diff ? `${signed(diff, "point")} ${since}` : `No change ${since}`;
}

/** The Monday (UTC) that starts the week of `ts`. */
export const weekStart = (ts: number) => (Math.floor((Math.floor(ts / DAY_SECS) + 3) / 7) * 7 - 3) * DAY_SECS;

/** Events counted per week from the week of `from` to this week. A week with none is a real zero. */
export function perWeek(times: number[], from: number, now: number): { start: number; count: number }[] {
  const end = weekStart(now);
  const first = Math.max(Math.min(weekStart(from), end), end - (MAX_WEEKS - 1) * WEEK_SECS);
  const weeks = [];
  for (let start = first; start <= end; start += WEEK_SECS) {
    weeks.push({ start, count: times.filter((t) => weekStart(t) === start).length });
  }
  return weeks;
}

export function median(values: number[]): number | null {
  const v = [...values].sort((a, b) => a - b);
  return v.length ? (v[Math.floor((v.length - 1) / 2)] + v[Math.floor(v.length / 2)]) / 2 : null;
}

/** Whole-number ticks from zero that cover `max`. */
export function ticks(max: number): number[] {
  const raw = Math.max(max, 1) / 4;
  const pow = 10 ** Math.floor(Math.log10(Math.max(raw, 1)));
  const step = [1, 2, 5, 10].map((m) => m * pow).find((s) => s >= raw)!;
  return Array.from({ length: Math.ceil(Math.max(max, 1) / step) + 1 }, (_, i) => i * step);
}

/** The unit a duration axis reads best in. */
export function durationUnit(maxSecs: number): { secs: number; word: string } {
  if (maxSecs < 2 * 3600) return { secs: 60, word: "min" };
  if (maxSecs < 2 * DAY_SECS) return { secs: 3600, word: "h" };
  return { secs: DAY_SECS, word: "d" };
}

/** Finished items by the agent that authored them, most first; several authors and no signal are their own rows. */
export function agentCounts(done: TimelineItem[]): { name: string; count: number }[] {
  const by = new Map<string, number>();
  for (const i of done) {
    const authors = i.agents.filter((a) => a.role === "authored");
    const name = i.conflict || authors.length > 1 ? "More than one author" : authors.length ? AGENT_NAMES[authors[0].agent] : "Unknown";
    by.set(name, (by.get(name) ?? 0) + 1);
  }
  return [...by].map(([name, count]) => ({ name, count })).sort((a, b) => Number(a.name === "Unknown") - Number(b.name === "Unknown") || b.count - a.count || a.name.localeCompare(b.name));
}

/** Why there are no merged pull requests to draw, and what would fill the chart. */
export function noMergesText(github: string): string {
  const why: Record<string, string> = {
    ok: "No merged pull request was found. A merge shows up here once one lands.",
    partial: "GitHub was read only partly and no merged pull request came back. Read again to retry.",
    off: "GitHub PRs is off. Turn it on at the top of the window to see merges.",
    "no-remote": "This project has no GitHub remote, so there are no pull requests to read.",
    "no-gh": "The gh command was not found. Install it and sign in to see merges.",
    "remote-only": "This project is not checked out, so its pull requests are not read here.",
  };
  return why[github] ?? "GitHub could not be read. Read again to retry.";
}

/** A row's text for display, masked for a private repository while Hide private is on. */
export const itemText = (i: Pick<TimelineItem, "text" | "rowId">, isPrivate: boolean, hidePrivate: boolean) =>
  shown({ text: i.text, rowId: i.rowId, private: isPrivate }, hidePrivate);

export const SOURCE_WORDS: Record<TimelineItem["source"], string> = {
  pulls: "from the pull request",
  commit: "from the commit that ticked it",
  none: "nothing to read",
};

/** The project the view stays on: the one picked, else the first one seen, so a running scan does not move it. */
export const pinProject = (picked: string | null, paths: string[]): string | null => picked ?? paths[0] ?? null;

/** What is missing from the timeline, or an empty list when it is whole. */
export function timelineNotes(t: Timeline, masked: boolean): string[] {
  const status: Record<string, string> = {
    "no-history": "No saved history of the task lists yet.",
    "no-tracker": "No task list files, so there is no progress to follow.",
    "remote-only": "Not checked out: there is no history to read.",
    "partial-clone": "This is a partial clone, and reading its history with this git would download into it. Git 2.45 or later reads it without.",
  };
  const notes: string[] = [];
  if (t.status !== "ok") notes.push(status[t.status] ?? (masked ? "The history could not be read." : `The history could not be read: ${t.status}`));
  if (t.limited) notes.push("Only the most recent history was read.");
  if (t.incomplete && t.status === "ok") notes.push("Some versions of a task list file could not be read.");
  if (t.pullsLimited) notes.push("Only the most recently updated pull requests were read: rows citing older ones have no time to merge, and when none they cite was read, their agent comes from the ticking commit.");
  const github = sourceNote({ github: t.github, agents: [], pulls: [], unknown: { pulls: 0, commits: 0, branches: 0 }, conflicts: 0, limited: false });
  if (github && t.status === "ok") notes.push(`${github}. Times to merge need the pull requests.`);
  return notes;
}
