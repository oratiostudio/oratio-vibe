/** What an item waits for and what waits for it, as the core read it from the rows (`depends.rs`, `Queue.waits`). */
import { itemView } from "./board";
import type { Item, Project } from "./types";

type From = Pick<Project, "items" | "queue">;
const pick = (p: From, ids: string[]): Item[] => ids.flatMap((id) => p.items.find((i) => i.id === id) ?? []);

/** The unfinished items that this one waits for. */
export const waitsFor = (p: From, id: string): Item[] => pick(p, p.queue.waits?.[id] ?? []);

/** The items that wait for this one. `more`: how many others each of them still waits for. */
export const unblocks = (p: From, id: string): { item: Item; more: number }[] =>
  Object.entries(p.queue.waits ?? {}).filter(([, on]) => on.includes(id)).flatMap(([w, on]) => pick(p, [w]).map((item) => ({ item, more: on.length - 1 })));

const MOST_NAMES = 2, LONGEST = 40;
const short = (i: Item): string => { const v = itemView(i, false), t = [...v.rest]; return v.tag ?? (t.length > LONGEST ? `${t.slice(0, LONGEST).join("").trimEnd()}…` : v.rest); };

/** The same in a line of a card: "MP4, Bake bread and 2 more". */
export function names(items: Item[], masked: boolean): string {
  if (masked) return `${items.length} ${items.length === 1 ? "item" : "items"}`;
  const more = items.length - MOST_NAMES;
  return items.slice(0, MOST_NAMES).map(short).join(", ") + (more > 0 ? ` and ${more} more` : "");
}

export const moreText = (more: number): string => (more ? `also waits for ${more} other${more === 1 ? "" : "s"}` : "");
