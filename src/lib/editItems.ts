/** Changing and adding work items in a tracker file (docs/specs/managed-program.md, section 6.5), and changing goals and what the product will not do (docs/specs/companion.md, section 9). The words and choices; `edit_items.rs` plans, `project_files.rs` writes. */
import { needsOf, type Need } from "./readiness";
import type { Item, State } from "./types";

type At = { file: string; line: number };
export type Edit =
  | ({ type: "state"; hash: string; to: State } & At)
  | ({ type: "priority"; hash: string; to: string | null } & At)
  | ({ type: "answer"; text: string; answer: string } & At)
  | { type: "add"; file: string; after: number; section: string | null; items: string[] }
  // `was`: the words as they were read, so that a change made in the file meanwhile is seen
  | ({ type: "words"; hash: string; part: WordPart; was: string; to: string } & At)
  | ({ type: "goal"; id: string; part: WordPart; was: string; to: string } & At)
  | { type: "notFor"; file: string; was: string; to: string };
export type WordPart = "text" | "check";
/** As the file has them. null: only to be changed in the file. A check that is not written down is empty. */
export interface Words { text: string | null; check: string | null }
/** What the product will not do. */
export interface NotForWords { file: string; text: string }
/** What would change, as shown before it is saved. */
export interface Change { file: string; /** From 1. */ line: number; above: string[]; removed: string[]; added: string[]; below: string[]; digest: string }
/** The states and priorities it can be given; `null` takes the priority away. */
export interface ItemRow extends Words { state: State; states: State[]; priority: string | null; priorities: (string | null)[] }
/** `section`: null is the end of the file. */
export interface Place { file: string; after: number; section: string | null; open: number }
export interface Gate { /** What is required and not met. */ left: string[]; aside: { why: string; at: string } | null; /** It has items already, so the hold can be set aside. */ underWay: boolean }
/** An unfinished item that new ones can wait for. `name`: how a row names it so that the app finds it. */
export interface Before { text: string; name: string }
export interface AddItemsInfo { places: Place[]; gate: Gate; before: Before[] }
export interface SavedEdit { file: string; line: number; notNoted: string | null }

/** The need that `set_need_aside_cmd` takes for the hold on new items. As `HOLD` in `survey.rs`. */
export const HOLD = "newItems";
/** As in `edit_items.rs`. */
export const MAX_ITEMS = 50;
export const MAX_ITEM_TEXT = 300;
export const MAX_WORDS = 2000;
export const MAX_SECTION = 4000;

export const canEdit = (i: Pick<Item, "kind">): boolean => i.kind === "checkbox" || i.kind === "table";
export const isHeld = (g: Gate): boolean => g.left.length > 0 && !(g.aside && g.underWay);

/** One item a line. A list or checkbox mark that was pasted along is not part of it. */
export const itemLines = (text: string): string[] => text.split("\n").map((l) => l.replace(/^\s*(?:[-*+]\s+)?(?:\[ \]\s+)?/, "").trim()).filter(Boolean);

/** A check that stays whole inside `(done when: …)`: one line, no backticks, and a bracket without its pair made square. */
export function checkText(check: string): string {
  const chars = [...check.replace(/`/g, "'").replace(/\s+/g, " ").trim()];
  const open: number[] = [];
  chars.forEach((c, i) => {
    if (c === "(") open.push(i);
    else if (c === ")" && open.pop() === undefined) chars[i] = "]";
  });
  for (const i of open) chars[i] = "[";
  return chars.join("");
}

/** Goal, value and effort marks, which count only at the very end of a row (`marks.rs`). */
const END_MARKS = /(?:\s+\((?:goal|value|effort):\s*[^()`]+\))+\s*$/i;
/** The line changed by `f`, with the marks at its end still at its end. */
function beforeMarks(line: string, f: (own: string) => string): string {
  const at = line.search(END_MARKS);
  return at < 0 ? f(line) : f(line.slice(0, at)) + line.slice(at);
}

/** The one new item with its acceptance check. With more than one item nothing says whose it is, so none gets it. */
export const checkedLines = (items: string[], check: string): string[] => {
  const said = checkText(check);
  return said && items.length === 1 ? [beforeMarks(items[0], (i) => `${i} (done when: ${said})`)] : items;
};

/** The same lines, each saying what it waits for, in words that `depends.rs` reads. */
export const waitingLines = (items: string[], names: string[]): string[] =>
  names.length ? items.map((line) => beforeMarks(line, (i) => `${i.replace(/[\s.,;:]+$/, "")}, depends on ${names.join(", and after ")}`)) : items;

/** A line without its code spans. As in `done_when.rs`, a span ends at the next run of as many backticks as it began with. */
function withoutCode(line: string): string {
  const runs = [...line.matchAll(/`+/g)];
  let out = "", at = 0;
  for (const [n, run] of runs.entries()) {
    if (run.index < at) continue;
    const end = runs.slice(n + 1).find((r) => r[0].length === run[0].length);
    out += line.slice(at, run.index);
    at = (end ?? run).index + run[0].length;
  }
  return out + line.slice(at);
}

/** The acceptance checks in a line, and whether the last one goes on to its end. Those in backticks are only quoted. */
function checksIn(line: string): { count: number; open: boolean } {
  const [, ...said] = withoutCode(line).split(/\(done when:/i);
  let depth = 0;
  for (const [n, part] of said.entries()) {
    if (n === 0 || depth === 0) depth = 1; else depth++;
    for (const c of part) if (depth && (c === "(" || c === ")")) depth += c === "(" ? 1 : -1;
  }
  return { count: said.length, open: depth > 0 };
}

/** Why these cannot be added, or null. */
export function itemsProblem(items: string[]): string | null {
  if (items.length > MAX_ITEMS) return `At most ${MAX_ITEMS} items can be added at once.`;
  const checks = items.map(checksIn);
  if (checks.some((c) => c.open)) return "The bracket of a (done when: …) is not closed.";
  if (checks.some((c) => c.count > 1)) return "An item can have one acceptance check. Write it in the line or in the field, not in both.";
  const long = items.filter((i) => [...i].length > MAX_ITEM_TEXT).length;
  return long ? `${long === 1 ? "One item is" : `${long} items are`} longer than ${MAX_ITEM_TEXT} characters.` : null;
}

/** Why the new words cannot be shown as a change, or null. `optional`: they can be taken away. */
export function wordsProblem(to: string, was: string, max: number, optional: boolean): string | null {
  if (!to.trim()) return optional && was ? null : "Write what it should say.";
  if (to.trim() === was.trim()) return "Nothing is changed yet.";
  return [...to.trim()].length > max ? `At most ${max} characters can be saved.` : null;
}

export const placeText = (p: Place): string => `${p.file}, ${p.section === null ? "at the end" : `under "${p.section}"`}${p.open ? ` (${p.open} open)` : ""}`;
/** A name for each place that stays when lines above it come or go. */
export function placeKeys(all: Place[]): string[] {
  const seen = new Map<string, number>();
  return all.map((p) => { const k = `${p.file}\n${p.section === null ? "" : `# ${p.section}`}`; const n = seen.get(k) ?? 0; seen.set(k, n + 1); return `${k}\n${n}`; });
}
/** Where there is unfinished work first. */
export const firstPlace = (all: Place[]): number => Math.max(0, all.findIndex((p) => p.open > 0));

export const savedText = (s: SavedEdit): string => `Saved in ${s.file}, line ${s.line}. It is not committed yet.`;

/** For an item that is in progress while something required is known to be missing. Under way means "started", whoever started it. */
export function earlyText(i: Pick<Item, "state" | "kind">, needs: Need[] | undefined): string {
  const n = needsOf(needs ?? [], true).filter((x) => x.state === "missing").length;
  return n && i.state === "partial" && canEdit(i) ? `Started before the project was ready: ${n} required ${n === 1 ? "thing is" : "things are"} missing.` : "";
}
