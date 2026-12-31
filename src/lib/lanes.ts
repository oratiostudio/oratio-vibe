import { itemsIn, LANES, STATE_META } from "./format";
import type { Item, LaunchedSession, Project, State } from "./types";

/** The board's columns: an item's state, and apart from those, built items that still list something to check. */
export type LaneId = State | "check";
export const LANE_ORDER: LaneId[] = [LANES[0], "check", ...LANES.slice(1)];
export const laneMeta = (lane: LaneId): { label: string; glyph: string; lane: string } =>
  lane === "check" ? { label: "Needs your check", glyph: "◆", lane: "check" } : STATE_META[lane];

/** A launch older than this no longer says that somebody is on the item, as with a branch claim. */
const HANDED_DAYS = 14;

/** "31 Dec", in the owner's time zone. */
const day = (at: number): string => new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "short" });

/** What a row says is left to check, when it also says the work is built: "Built … Left: …". */
export function leftToCheck(i: Pick<Item, "text" | "fullText" | "state">): string | null {
  if (i.state === "done" || i.state === "blocked") return null;
  const m = /\bBuilt\b[\s\S]*?\bLeft:\*{0,2}\s*([\s\S]+)/.exec(i.fullText ?? i.text);
  return m ? m[1].trim() : null;
}

/** `run`: listed in an approved run, which an agent works through one at a time, so the item is waiting its turn. */
export interface Handed { by: "pull" | "branch" | "launch" | "run"; note: string }

/** The items somebody is on: an open pull request or agent branch claims it, or it was handed to an agent from the app. By item id. */
export function handedItems(p: Project, launches: LaunchedSession[], now: number): Map<string, Handed> {
  const out = new Map<string, Handed>();
  const since = now - HANDED_DAYS * 86_400_000;
  // newest first, so the first one found for an item is the one said
  for (const l of launches) {
    const at = Date.parse(l.at);
    if ((l.result !== "started" && l.result !== "copied") || !(at >= since)) continue;
    for (const i of p.items) {
      if (!out.has(i.id) && l.items.includes(i.rowId ?? `#${i.hash}`)) out.set(i.id, l.from === "run" ? { by: "run", note: `Already in your agent run of ${day(at)}` } : { by: "launch", note: `Sent to an agent ${day(at)}` });
    }
  }
  for (const h of p.queue?.onHold ?? []) {
    if (h.stale || !h.reason.startsWith("claimed by ")) continue;
    const pull = /pull request #\d+/.exec(h.reason);
    out.set(h.id, pull ? { by: "pull", note: `In ${h.reason.includes("draft") ? "draft" : "open"} ${pull[0]}` } : { by: "branch", note: "An agent has a branch for this" });
  }
  return out;
}

/** The column of an item. Built and waiting wins over an old hand-over; a blocked or finished item stays where it is. */
export function laneOf(i: Item, handed: Map<string, Handed>): LaneId {
  if (i.state === "done" || i.state === "blocked") return i.state;
  if (leftToCheck(i) !== null) return "check";
  const by = handed.get(i.id)?.by;
  return by && by !== "run" ? "partial" : i.state;
}

export const itemsInLane = (p: Project, lane: LaneId, handed: Map<string, Handed>): Item[] =>
  (lane === "check" || lane === "partial" ? [...itemsIn(p, "partial"), ...itemsIn(p, "todo")] : itemsIn(p, lane))
    .filter((i) => laneOf(i, handed) === lane);
