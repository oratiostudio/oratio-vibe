// The goals a project wrote down, and the items that name them.
import type { Goal, Item, Project } from "./types";

export interface GoalRow { goal: Goal; items: Item[]; done: number }

export const hasGoals = (p: Project): boolean => (p.goals?.list.length ?? 0) > 0;

/** Each goal with the items that name it, unfinished ones first. */
export function goalRows(p: Project): GoalRow[] {
  const g = p.goals;
  if (!g) return [];
  return g.list.map((goal) => {
    const items = p.items.filter((i) => g.cited[i.id]?.includes(goal.id));
    const done = items.filter((i) => i.state === "done");
    return { goal, items: [...items.filter((i) => i.state !== "done"), ...done], done: done.length };
  });
}

/** Unfinished items that name no goal. What is done is not asked about. */
export const withoutGoal = (p: Project): Item[] => (hasGoals(p) ? p.items.filter((i) => i.state !== "done" && !p.goals!.cited[i.id]) : []);

/** Rows done of the rows that name the goal: it counts rows, not outcomes. */
export const progressText = (r: GoalRow): string =>
  r.items.length ? `${r.done} of ${r.items.length} ${r.items.length === 1 ? "item" : "items"} done` : "No item names it";
