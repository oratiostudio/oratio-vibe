// What the watcher read of a project's pull requests and default branch on GitHub.
import type { Mark } from "./live";
import type { Project } from "./types";

export type CheckState = "unknown" | "noChecks" | "pending" | "passed" | "failed" | "skipped";

export interface GithubLook {
  branchHead: string | null;
  branch: CheckState;
  /** One that is missing was not read. */
  pulls: { number: number; head: string; checks: CheckState }[];
  /** In the default branch, which is not known to be green with them yet. `seen` is in seconds. */
  merged: { number: number; mergeCommit: string; seen: number }[];
  /** Everything above was read. */
  whole: boolean;
}

export const CHECK_STATES: Record<CheckState, Mark> = {
  passed: { glyph: "✓", word: "checks passed", tone: "ok" },
  failed: { glyph: "✕", word: "checks failed", tone: "bad" },
  pending: { glyph: "◐", word: "checks running", tone: "warn" },
  skipped: { glyph: "–", word: "checks skipped", tone: "idle" },
  noChecks: { glyph: "–", word: "no checks", tone: "idle" },
  unknown: { glyph: "?", word: "checks not known", tone: "idle" },
};

/** Not in the look, or no look at all: not known, never "passed" or "none". */
export const pullChecks = (look: GithubLook | null | undefined, n: number): CheckState => look?.pulls.find((x) => x.number === n)?.checks ?? "unknown";

/** What on GitHub needs a look, in words for a project's card. */
export function githubTrouble(p: Pick<Project, "prs">, look: GithubLook | null | undefined): string[] {
  const failed = p.prs.filter((x) => pullChecks(look, x.number) === "failed").length;
  return [
    look?.branch === "failed" ? "default branch: checks failed" : [],
    failed ? `${failed} pull request${failed === 1 ? "" : "s"} with failed checks` : [],
  ].flat();
}

/** Why GitHub is not asked right now. */
export const waitText = (until: number): string =>
  `GitHub is asked again by itself at ${new Date(until).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}: its limit for this account is used up, or nearly. Refresh on a project and pages that read GitHub when you open them still ask.`;
