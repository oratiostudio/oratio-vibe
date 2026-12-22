import type { Timeline, TimelineItem, TimelinePoint } from "./types";
import { sourceNote } from "./agents";
import { shown } from "./org";

/** The day in UTC, the way the points are grouped. */
export const day = (ts: number) => new Date(ts * 1000).toISOString().slice(0, 10);

export const CHART = { width: 760, height: 200, left: 40, right: 12, top: 10, bottom: 24 };

export interface Dot { x: number; y: number; label: string }

/** Percent done against time, as a step line: progress holds until the next change. */
export function progressLine(points: TimelinePoint[]): { dots: Dot[]; path: string } {
  const { width, height, left, right, top, bottom } = CHART;
  const first = points[0]?.ts ?? 0;
  const span = (points[points.length - 1]?.ts ?? 0) - first;
  const x = (ts: number) => Math.round((span ? left + ((ts - first) / span) * (width - left - right) : (left + width - right) / 2) * 10) / 10;
  const y = (percent: number) => Math.round((top + (1 - percent / 100) * (height - top - bottom)) * 10) / 10;
  const dots = points.map((p) => ({ x: x(p.ts), y: y(p.percent), label: pointLabel(p) }));
  const path = dots.map((d, i) => (i ? `H${d.x}V${d.y}` : `M${d.x} ${d.y}`)).join("");
  return { dots, path };
}

export function pointLabel(p: TimelinePoint): string {
  const total = p.counts.done + p.counts.partial + p.counts.todo + p.counts.blocked;
  return `${day(p.ts)}: ${p.percent}% done, ${p.counts.done} of ${total} items finished`;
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
