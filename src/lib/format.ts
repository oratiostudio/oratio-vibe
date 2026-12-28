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

const TOKEN = "(done when:";

/** `text` without its `(done when: …)`, for where the check is shown on its own or may not be shown. Brackets inside are counted, as in
 * `planning.rs`. One that is cut off goes to the end. */
export function withoutCheck(text: string): string {
  const low = text.toLowerCase();
  let out = "", from = 0;
  for (let at = low.indexOf(TOKEN); at >= 0; at = low.indexOf(TOKEN, from)) {
    let depth = 1, end = at + TOKEN.length;
    for (; end < text.length && depth > 0; end++) {
      if (text[end] === "`" && text.indexOf("`", end + 1) > 0) end = text.indexOf("`", end + 1);
      else if (text[end] === "(") depth++;
      else if (text[end] === ")") depth--;
    }
    out += text.slice(from, at);
    from = depth > 0 ? text.length : end;
    if (depth > 0 && text.endsWith("…")) out = `${out.trimEnd()}…`;
  }
  return from === 0 && out === "" ? text : (out + text.slice(from)).replace(/\s+/g, " ").trim();
}

/** `text` without the table cell that is its `check`, where a table put that cell into the text. As `without_cell`. */
export function withoutCell(text: string, check: string): string {
  if (text.startsWith(`${check} — `)) return text.slice(check.length + 3);
  for (let at = text.indexOf(" — "); at >= 0; at = text.indexOf(" — ", at + 1)) {
    const tail = text.slice(at + 3);
    if (tail === check || (tail.endsWith("…") && check.startsWith(tail.slice(0, -1).trimEnd()))) return text.slice(0, at);
  }
  return text;
}

/** A title for where the check is shown on its own. */
export const titleOf = (text: string, check: string): string => withoutCell(withoutCheck(text), check);

/** The prompt of an item without its check, for when the app could not say whether it may leave. As `withhold_from_prompt`. */
export const withoutChecks = (prompt: string): string =>
  prompt.replace(/Its check, copied from the tracker: «[^»]*»\.?/g, "Its check is withheld: read it in the tracker, at the file and line above.")
    .replace(/\(done when:(?:.*(?=" \([^"]*:\d+[,)])|.*$)/gi, "");

export function taskPrompt(p: Project, it: Item): string {
  const check = p.planned?.[it.id]?.doneWhen;
  // the two marks are what the app takes the check out by, so the check itself has neither
  const done = check
    ? `Its check, copied from the tracker: «${check.replace(/[«»]/g, "'")}». In the pull request, add a part named "Done when": the check, and how you tried it.`
    // a repository that is not checked out has no checks read
    : p.remoteOnly ? `In the pull request, add a part named "Done when": the row's acceptance check, or the one you used where it has none, and how you tried it.`
    : `No acceptance check is written down for it: in the pull request, add a part named "Done when" with the check you used and how you tried it.`;
  return `Pick up this task in ${p.name}: "${check ? withoutCell(it.text, check) : it.text}" (${it.file}:${it.line}${it.section ? `, under ${it.section}` : ""}). Read that section first, check for in-flight claims or open pull requests that touch the same files, then propose a short plan before changing anything. ${done}`;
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
