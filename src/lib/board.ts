import { shown } from "./org";
import { withoutCheck, worktreeLine } from "./format";
import type { Item, WorktreeInfo } from "./types";

// An id like the core's `row_id` (`PX-03`, `Q54`), followed by a separator: a dash, colon, dot or bar.
const LEADING_ID = /^([A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})(?:\s*[—–:|·]\s*|\s+-\s+|\.\s+)(?=\S)/;

/** Split a leading item id off a title, for display only. Priorities (`P0` to `P3`) are not ids. */
export function splitId(text: string): { tag: string | null; rest: string } {
  const m = LEADING_ID.exec(text);
  return m && !/^P[0-3]$/.test(m[1]) ? { tag: m[1], rest: text.slice(m[0].length) } : { tag: null, rest: text };
}

/** The last heading of a section path such as "Roadmap › Phase 2". */
export const shortSection = (section: string): string => section.split(" › ").pop() ?? section;

/** What the board and the details may show of an item. `masked`: a private repository while Hide private is on. `check`: its acceptance
 * check, which is shown on its own and so not in the title too. */
export function itemView(i: Pick<Item, "text" | "section" | "file" | "rowId">, masked: boolean, check?: string) {
  if (masked) {
    const full = shown({ text: i.text, private: true, rowId: i.rowId }, true);
    return { ...splitId(full), full, section: "", short: "" };
  }
  const section = i.section || i.file;
  const text = check ? withoutCheck(i.text) : i.text;
  return { ...splitId(text), full: text, section, short: i.section ? shortSection(i.section) : i.file };
}

/** Search by id, title and section, over what is on screen only, so a masked item cannot be found by its hidden words. */
export function matchesQuery(i: Item, query: string, masked: boolean): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const v = itemView(i, masked);
  return [masked ? "" : i.rowId ?? "", v.full, v.section].some((s) => s.toLowerCase().includes(q));
}

/** Stand-ins for names that carry item words: branches are slugs of item text, and worktrees are named after tasks. */
export const PRIVATE_BRANCH = "Private branch";
export const PRIVATE_WORKTREE = "Private worktree";
export const UNLOCK = "Turn off “Hide private”";

/** An error from a read can quote a branch, a path or a row, so a masked view says only that it failed. */
export const errorText = (error: string, masked: boolean): string => (masked ? "could not be read" : error);

/** What a launch button reports. A failure can quote a path or a branch, so a masked view says only that it failed. */
export const actionText = (msg: { ok: boolean; text: string }, masked: boolean): string => (masked && !msg.ok ? "That did not work." : msg.text);

/** A card's worktree line. A worktree is named after its task, so a masked one is not named. */
export const worktreeText = (w: WorktreeInfo, masked: boolean): string => (masked ? "in a private worktree" : worktreeLine(w));

/** The ids before and after one in a column; null at the ends or when it is not in the list. */
export function neighbours(ids: string[], id: string): { prev: string | null; next: string | null; at: number } {
  const at = ids.indexOf(id);
  return at < 0 ? { prev: null, next: null, at } : { prev: ids[at - 1] ?? null, next: ids[at + 1] ?? null, at };
}

/** Which way an arrow key steps through a column: -1, 1, or 0 when the key is someone else's (a modifier, or a field). */
export function arrowStep(e: { key: string; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }, inField: boolean): -1 | 0 | 1 {
  if (inField || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return 0;
  return e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
}

/** Whether a dialog must take focus back: it is outside, or on a control that has just been disabled. */
export const focusLost = (dialog: { contains: (n: Node | null) => boolean }, active: Element | null): boolean =>
  !active || !dialog.contains(active) || active.matches(":disabled");

/** Where Tab must go so focus stays inside a dialog: an index to move to, or null to let the browser move it. */
export function trapIndex(count: number, at: number, back: boolean): number | null {
  if (count === 0) return null;
  if (back) return at <= 0 ? count - 1 : null;
  return at < 0 || at === count - 1 ? 0 : null;
}
