// Owners, due dates and milestones a project wrote down (docs/specs/managed-program.md, 6.4). A date is what was typed: nothing is forecast.
import type { Item, Planned, Project } from "./types";

/** An item counts as due soon this many days before its date, and on it. */
export const SOON_DAYS = 7;

/** The calendar day here, as YYYY-MM-DD. */
export const todayOf = (d: Date): string => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

const daysBetween = (from: string, to: string) => Math.round((Date.parse(to) - Date.parse(from)) / 86_400_000);

export function dueNote(due: string, today: string): string | null {
  const days = daysBetween(today, due);
  if (days < 0) return `overdue since ${due}`;
  return days <= SOON_DAYS ? `due ${due}` : null;
}

/** A row that says only its goal, value or effort is no part of a milestone. */
const isDated = (x: Planned | undefined): x is Planned => !!x && [x.owner, x.due, x.badDue, x.milestone].some((v) => v !== undefined);

export const hasPlanned = (p: Project): boolean => Object.values(p.planned ?? {}).some(isDated);

export interface DueRow { item: Item; planned: Planned; note: string }

/** Unfinished items that are overdue or due soon. */
export const dueRows = (p: Project, today: string): DueRow[] =>
  p.items.flatMap((item) => {
    const planned = p.planned?.[item.id];
    const note = item.state !== "done" && planned?.due ? dueNote(planned.due, today) : null;
    return note ? [{ item, planned: planned!, note }] : [];
  });

export interface Milestone { /** null: rows with a date or an owner and no milestone. */ name: string | null; rows: { item: Item; planned: Planned }[]; done: number; /** The latest date written on a row. */ due: string | null }

/** Each milestone with its items, unfinished first; the one with the earliest latest date first, those without a date after. */
export function milestones(p: Project): Milestone[] {
  const by = new Map<string | null, Milestone>();
  for (const item of p.items) {
    const planned = p.planned?.[item.id];
    if (!isDated(planned)) continue;
    const name = planned.milestone ?? null;
    const m = by.get(name) ?? { name, rows: [], done: 0, due: null };
    m.rows.push({ item, planned });
    if (item.state === "done") m.done++;
    if (planned.due && (!m.due || planned.due > m.due)) m.due = planned.due;
    by.set(name, m);
  }
  const last = (m: Milestone) => (m.name === null ? 2 : m.due ? 0 : 1);
  const all = [...by.values()].sort((a, b) => last(a) - last(b) || (a.due ?? "").localeCompare(b.due ?? ""));
  for (const m of all) m.rows.sort((a, b) => Number(a.item.state === "done") - Number(b.item.state === "done"));
  return all;
}
