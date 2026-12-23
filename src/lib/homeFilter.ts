import type { Programme } from "./types";
import type { Slot } from "./useProjects";

export type Filter = "all" | "agentic" | "attention" | "roadmap";
/** The choices of Home's "Show" menu: what each is called and what it keeps. "attention" is `needsAttention`. */
export const FILTERS: [Filter, string, string][] = [
  ["all", "All projects", "Every project in the scan."],
  ["agentic", "🤖 Uses AI", "Projects with signs of AI coding agents."],
  ["attention", "Loose ends", "Blocked items, uncommitted changes, or an active branch with no pull request."],
  ["roadmap", "Has a roadmap", "Projects with items read from a task list."],
];

/** What Home is filtered to: a project group (by name) or one repository (by path). */
export type Pick = { kind: "group"; name: string } | { kind: "repo"; path: string };

/** The filtered selection: its name, and the paths whose cards and work items belong to it. */
export interface Scope { name: string; paths: Set<string> }

export const samePick = (a: Pick | null, b: Pick | null): boolean =>
  !!a && !!b && (a.kind === "group" ? b.kind === "group" && a.name === b.name : b.kind === "repo" && a.path === b.path);

/** Clicking what is already selected removes the filter. */
export const togglePick = (current: Pick | null, next: Pick): Pick | null => (samePick(current, next) ? null : next);

/** "Clear filter" goes away with the filter, so focus moves to the "Show" menu. */
export function focusFilter(home: ParentNode | null): void {
  home?.querySelector<HTMLElement>("#home-show")?.focus({ preventScroll: true });
}

/** "Show all" goes away with the filter, so focus moves to the toggle that was pressed instead of the top of the page. */
export function focusPicked(home: ParentNode | null): void {
  home?.querySelector<HTMLElement>('.pick[aria-pressed="true"]')?.focus({ preventScroll: true });
}

/**
 * Null when nothing is picked, or the picked group or repository is gone. A group holds the paths it lists and nothing
 * else: a repository that is not checked out belongs to it only when listed.
 */
export function scopeOf(pick: Pick | null, groups: Programme[], slots: Record<string, Slot>): Scope | null {
  if (!pick) return null;
  if (pick.kind === "group") {
    const g = groups.find((x) => x.name === pick.name);
    return g ? { name: g.name, paths: new Set(g.projects) } : null;
  }
  const s = slots[pick.path];
  return s ? { name: s.data?.name ?? pick.path.split("/").pop()!, paths: new Set([pick.path]) } : null;
}
