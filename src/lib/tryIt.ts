// The Try it page: what to try for each goal and item, and what the owner said after trying it (docs/specs/companion.md, section 13).
import { checkedLines, itemsProblem } from "./editItems";
import { titleOf } from "./format";
import { isRow } from "./priorities";
import { localDay } from "./record";
import type { Project } from "./types";

export type On = "item" | "goal";
export type Verdict = "pass" | "fail";
/** `changed`: only a check with other words was marked. */
export type Mark = { state: Verdict; /** When it was marked. */ at: string } | { state: "changed" };
/** By `Item.id` and by goal id. What has none was not tried. */
export interface Marks { items: Record<string, Mark>; goals: Record<string, Mark>; /** Marks were left out: it cannot be told whether they are for this repository. */ unsure: boolean }
/** `rowId`: null for an item without one. */
export interface Try { on: On; id: string; rowId: string | null; title: string; check: string | null }
export interface TryGroup { label: string; rows: Try[] }

/** Rows of one group that are drawn at first, and with each "Show more". */
export const STEP = 30;

/** Goals first, then what is built, under way and not built. In each, what has a check comes first. */
export function tryGroups(p: Project): TryGroup[] {
  const rows = p.items.filter(isRow);
  const of = (label: string, states: string[]): TryGroup => ({ label, rows: rows.filter((i) => states.includes(i.state)).map((i) => ({ on: "item", id: i.id, rowId: i.rowId ?? null, title: titleOf(i), check: i.doneWhen ?? null })) });
  const goals: Try[] = (p.goals?.list ?? []).map((g) => ({ on: "goal", id: g.id, rowId: g.id, title: g.text, check: g.check }));
  return [{ label: "Goals", rows: goals }, of("Done items", ["done"]), of("Items in progress", ["partial"]), of("Items not started or blocked", ["todo", "blocked"])]
    .filter((g) => g.rows.length > 0)
    .map((g) => ({ ...g, rows: [...g.rows.filter((r) => r.check !== null), ...g.rows.filter((r) => r.check === null)] }));
}

export const markOf = (m: Marks, r: Try): Mark | undefined => (r.on === "goal" ? m.goals : m.items)[r.id];

/** As in `try_it.rs`: the app shows a long check cut off, and a mark covers only words that were shown. */
export const isCut = (check: string): boolean => check.endsWith("…");

export function markText(m: Mark | undefined): string {
  if (!m) return "Not tried";
  if (m.state === "changed") return "⚠ The check changed since you marked it: try it again";
  return `${m.state === "pass" ? "✓ Passed" : "✕ Failed"}, marked on ${localDay(new Date(m.at))}`;
}

/** Marks that are not read back as they are shown, outside of the code they came from. */
const LOST = /`|\*\*|__|\]\(|<!--/;

/** The new item for a check that failed, as one line for Add items. The check goes along where the line stays short enough and is read back with the same words. */
export function fixText(r: Try, at: string): string {
  const own = r.rowId && r.title.startsWith(r.rowId) ? r.title.slice(r.rowId.length).replace(/^[\s:.)\]–—-]+/, "") : r.title;
  // up to where a row can go on with what it waits for or a note: that would count for the new item too
  const words = [...own.replace(/[`"]/g, "").split(/[,;(]|\b(?:depend|block|wait)/i)[0].trim()];
  const title = words.length > 60 ? `${words.slice(0, 60).join("").trimEnd()}…` : words.join("");
  // the title is what tells the branches of two such items apart, as an id is too short for that
  const name = [r.rowId, title && `"${title}"`].filter(Boolean).join(" ") || "an item";
  const bare = `Fix ${name}: it failed its check on ${localDay(new Date(at))}`;
  const [full] = checkedLines([bare], LOST.test(r.check ?? "") ? "" : r.check ?? "");
  return itemsProblem([full]) ? bare : full;
}
