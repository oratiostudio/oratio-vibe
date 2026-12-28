// What each open item is for, its rough value and effort, and the first release (docs/specs/companion.md, section 10). As the project's files
// say it: nothing is guessed, and what is not written down is named.
import type { Item, Project } from "./types";

export type Release = "first" | "later" | "unsaid";
export interface Priority { goal: string | null; value: string | null; effort: string | null; /** What is not written down. */ missing: string[] }

/** Rows of the project's own files: not issues, code comments or the status of a spec. */
export const isRow = (i: Pick<Item, "kind">): boolean => i.kind === "checkbox" || i.kind === "table" || i.kind === "bullet";

/** Ids and levels only, so nothing of it is left out under Hide private. */
export function priorityOf(p: Project, i: Item): Priority {
  const said = p.planned?.[i.id];
  const cited = p.goals?.cited[i.id] ?? [];
  const marked = said?.goal?.split(", ") ?? [];
  const unknown = [...new Set([...marked.filter((g) => !cited.includes(g)), ...(p.goals?.unknown ?? []).filter((u) => u.item === i.id).map((u) => u.goal)])];
  const missing: string[] = [];
  if (unknown.length) missing.push(`unknown goal ${unknown.join(", ")}`);
  else if (!cited.length) missing.push("no goal");
  if (!said?.value) missing.push("no value");
  if (!said?.effort) missing.push("no effort");
  return { goal: cited.join(", ") || null, value: said?.value ?? null, effort: said?.effort ?? null, missing };
}

/** Where a row stands to the cut line of its file. */
export function releaseOf(p: Project, i: Item): Release {
  const cut = p.cuts?.[i.file];
  return cut === undefined ? "unsaid" : i.line < cut ? "first" : "later";
}

export const RELEASE: Record<Release, string> = { first: "First release", later: "After the first release", unsaid: "In a file without a cut line" };

/** The open rows in the order of the files, by where they stand to the cut line. Groups without rows are left out. */
export function releases(p: Project): { release: Release; items: Item[] }[] {
  const open = p.items.filter((i) => isRow(i) && i.state !== "done");
  return (["first", "later", "unsaid"] as const).map((release) => ({ release, items: open.filter((i) => releaseOf(p, i) === release) })).filter((g) => g.items.length > 0);
}

export const hasCut = (p: Project): boolean => Object.keys(p.cuts ?? {}).length > 0;
