import type { Item, Project, State, WorktreeInfo } from "./types";

export function ago(ts: number, now = Date.now() / 1000): string {
  if (!ts) return "never";
  const d = Math.max(0, now - ts);
  if (d < 3600) return `${Math.max(1, Math.round(d / 60))}m ago`;
  if (d < 86400) return `${Math.round(d / 3600)}h ago`;
  if (d < 86400 * 60) return `${Math.round(d / 86400)}d ago`;
  return `${Math.round(d / 86400 / 30)}mo ago`;
}

export const STATE_META: Record<State, { label: string; glyph: string; lane: string }> = {
  partial: { label: "Now", glyph: "▶", lane: "now" },
  todo: { label: "Next", glyph: "○", lane: "next" },
  blocked: { label: "Blocked", glyph: "■", lane: "blocked" },
  done: { label: "Done", glyph: "✓", lane: "done" },
};
export const LANES: State[] = ["partial", "todo", "blocked", "done"];

/**
 * Why a project has "Loose ends", in words: blocked items, uncommitted changes, active branches with no pull request.
 * Branches count only when GitHub was read, so an unasked repository is not reported as lacking one.
 */
export function looseEnds(p: Project): string[] {
  const unraised = p.gh === "ok" ? p.branches.filter((b) => b.status === "active" && b.pr === null).length : 0;
  return [
    p.counts.blocked > 0 ? `${p.counts.blocked} blocked` : "",
    p.dirty > 0 ? `${p.dirty} uncommitted` : "",
    unraised > 0 ? `${unraised} ${unraised === 1 ? "branch" : "branches"} with no pull request` : "",
  ].filter(Boolean);
}

/** The "Loose ends" filter on Projects: the same rule as the reasons on the card. */
export const needsAttention = (p: Project): boolean => looseEnds(p).length > 0;

/** "Has a roadmap" on Projects: items were read from a task list. */
export const hasRoadmap = (p: Project): boolean => p.items.length > 0;

export function activityScore(p: Project): number {
  return p.counts.partial * 2 + p.prs.length * 3 + p.branches.filter((b) => b.status === "active").length + (p.dirty > 0 ? 2 : 0);
}

export function itemsIn(p: Project, s: State): Item[] {
  return p.items.filter((i) => i.state === s);
}

/** What an item says, without its acceptance check, which is shown on its own. */
export const titleOf = (i: Pick<Item, "text" | "bare">): string => i.bare ?? i.text;

/** The prompt of an item. Its acceptance check is not in it: the app adds that where it may leave (`start.rs`). */
export function taskPrompt(p: Project, it: Item): string {
  return `Pick up this task in ${p.name}: "${titleOf(it)}" (${it.file}:${it.line}${it.section ? `, under ${it.section}` : ""}). Read that section first, check for in-flight claims or open pull requests that touch the same files, then propose a short plan before changing anything. In the pull request, add a part named "Done when": the item's acceptance check, or the check you used where it has none, and how you tried it.`;
}

export function projectPrompt(p: Project): string {
  const src = p.sources.length ? ` Start with ${p.sources.slice(0, 3).join(", ")}.` : "";
  return `Review where ${p.name} stands and recommend what to pick up next.${src} List what is in flight, what is blocked, and the single best next task, then wait for my go-ahead.`;
}

/** The folder name of a worktree path. */
export const wtName = (path: string): string => path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || path;

/** How an evidence verdict reads. Advice only: it never decides what cleanup offers. Always a glyph and words, never colour alone. */
export const VERDICT: Record<string, { glyph: string; tone: "ok" | "warn" | "bad" | "idle"; text: string }> = {
  superseded: { glyph: "≡", tone: "ok", text: "already on the default branch" },
  "superseded-but-dirty": { glyph: "≡●", tone: "warn", text: "already on the default branch, but uncommitted edits remain" },
  "partly-on-default": { glyph: "◐", tone: "warn", text: "partly on the default branch" },
  "unique-work": { glyph: "★", tone: "bad", text: "holds work found nowhere else" },
  unknown: { glyph: "?", tone: "idle", text: "could not be decided" },
};
/** The words for a verdict; an unrecognised one reads as undecided so a newer core never shows as "fine". */
export const verdictText = (v: string): string => (VERDICT[v] ?? VERDICT.unknown).text;
export const verdictOf = (v: string) => VERDICT[v] ?? VERDICT.unknown;

/** Words for the glyph of a worktree status. */
export const WT_STATUS: Record<string, { glyph: string; tone: "ok" | "warn" | "bad" | "idle" }> = {
  SAFE: { glyph: "✓", tone: "ok" },
  "NEEDS COMMIT": { glyph: "●", tone: "warn" },
  "NEEDS PUSH": { glyph: "↑", tone: "warn" },
  "NEEDS MERGE": { glyph: "⑂", tone: "warn" },
  ABANDONED: { glyph: "○", tone: "idle" },
  CONFLICTED: { glyph: "✕", tone: "bad" },
};

/** One line for a Board card whose item has a worktree: where it is and what is going on there. */
export function worktreeLine(w: WorktreeInfo, now = Date.now() / 1000): string {
  const name = wtName(w.path);
  if (w.missing) return `in worktree ${name}, folder missing`;
  const agent = w.live?.some((c) => /claude|codex|copilot|cursor|agent|^(grok|grok-native|grok-\d[\w-]*\.[\w.-]+|agy)(\.exe)?$/i.test(c));
  if (agent) return `in worktree ${name}, agent live`;
  const days = w.lastCommitTs ? Math.floor((now - w.lastCommitTs) / 86400) : 0;
  const bits = [days >= 1 ? `idle ${days} day${days === 1 ? "" : "s"}` : "active today"];
  if (w.dirty > 0) bits.push(`${w.dirty} uncommitted`);
  return `in worktree ${name}, ${bits.join(", ")}`;
}
