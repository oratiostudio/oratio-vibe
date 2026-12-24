import { MASK, usdText } from "./amounts";
import { isPrivate } from "./org";
import type { LiveJob, LiveTokens, Project, PullCheckState, PullFlagKind, PullView, RunnerControl, RunnerLive, RunnerRefused } from "./types";

type Tone = "ok" | "warn" | "bad" | "idle";
export interface Mark { glyph: string; word: string; tone: Tone }

/** Every state has a glyph and a word, never colour alone. */
const STATES: Record<string, Mark> = {
  queued: { glyph: "○", word: "Queued", tone: "idle" },
  launching: { glyph: "▷", word: "Launching", tone: "warn" },
  building: { glyph: "▶", word: "Building", tone: "warn" },
  "PR open": { glyph: "⑂", word: "PR open", tone: "warn" },
  "checks running": { glyph: "◐", word: "Checks running", tone: "warn" },
  "in review": { glyph: "◉", word: "In review", tone: "warn" },
  merged: { glyph: "⇒", word: "Merged, waiting for green", tone: "ok" },
  done: { glyph: "✓", word: "Done", tone: "ok" },
  parked: { glyph: "‖", word: "Set aside", tone: "idle" },
  blocked: { glyph: "■", word: "Blocked", tone: "bad" },
  "needs decision": { glyph: "!", word: "Needs your decision", tone: "bad" },
  failed: { glyph: "✕", word: "Failed", tone: "bad" },
};
export const stateMark = (s: string): Mark => STATES[s] ?? { glyph: "?", word: s, tone: "idle" };

export const CHECKS: Record<PullCheckState, Mark> = {
  passed: { glyph: "✓", word: "passed", tone: "ok" },
  failed: { glyph: "✕", word: "failed", tone: "bad" },
  pending: { glyph: "◐", word: "pending", tone: "warn" },
  skipped: { glyph: "–", word: "skipped", tone: "idle" },
};

export const FLAGS: Record<PullFlagKind, string> = {
  "check-file": "Edits a build or check file",
  "removed-test-file": "Removes or moves away a test file",
  "removed-test": "Removes tests",
  "skipped-test": "Skips tests",
};

export function duration(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  return `${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h`;
}

/** States in which the job's clock no longer runs: it ends at the last change. */
const STOPPED = new Set(["done", "parked", "failed", "blocked", "needs decision"]);

export function elapsed(j: LiveJob, now: number): string {
  const end = STOPPED.has(j.job.state) ? j.job.updatedAt : now;
  return j.feed ? `${duration(end - j.feed.startedAt)} since the agent started` : `${duration(end - j.createdAt)} since approval`;
}

/** The budget figure is input plus output plus cache creation; cache reads are shown but not counted. */
export function tokenText(t: LiveTokens, hidden: boolean): string {
  if (hidden) return `Tokens ${MASK}`;
  const n = (v: number) => v.toLocaleString("en-US");
  return `${n(t.input + t.output + t.cacheCreation)} tokens (input ${n(t.input)}, output ${n(t.output)}, cache creation ${n(t.cacheCreation)}), plus ${n(t.cacheRead)} cache reads`;
}

export function estimateText(micros: number | null, incomplete: boolean, hidden: boolean): string | null {
  if (micros === null) return null;
  return `${incomplete && !hidden ? "at least " : ""}about ${usdText(micros / 1e6, hidden)} (estimate)`;
}

const REMOTE = /github\.com[:/]([^/\s]+\/[^/\s]+?)(?:\.git)?\/?$/;

/** Whether a repository's paths and check names must be masked: every one not known to be public. */
export function privateRepository(repository: string, projects: Project[]): boolean {
  const same = projects.filter((p) => REMOTE.exec(p.remote?.trim() ?? "")?.[1].toLowerCase() === repository.toLowerCase() || p.path.toLowerCase() === `remote:${repository}`.toLowerCase());
  return !same.length || same.some(isPrivate);
}

/** Why there are no lanes, or null when there are some. */
export function emptyNote(r: RunnerLive): string | null {
  if (r.type === "live") return r.jobs.length ? null : "The runner has no jobs.";
  if (r.reason === "off") return "The runner is off.";
  if (r.reason === "invalid") return "The running runner is older than this app and cannot answer. Restart project-runner from the same build.";
  return "The runner could not read its own records.";
}

/**
 * Which buttons a job gets. The runner has the last word: it refuses what the job's state does not allow
 * (a merged job waiting for a decision cannot be queued again, for one).
 */
export const jobControls = (state: string): { stop: boolean; again: boolean } => ({
  stop: !["done", "merged", "parked"].includes(state),
  again: ["parked", "blocked", "needs decision", "failed"].includes(state),
});

const CONTROLS: Record<RunnerControl["type"], string> = {
  approve: "Approve", start: "Retry", stop: "Stop", pause: "Pause", resume: "Resume", stopAll: "Stop all", resumeAll: "Undo Stop all",
};

const REFUSALS: Record<RunnerRefused["reason"], string> = {
  off: "the runner is off.",
  invalid: "the running runner is older than this app. Restart project-runner from the same build.",
  notEnabled: "the repository is not in the runner's list.",
  unsupported: "this runner cannot do it.",
  unavailable: "the runner could not read or write its records.",
  notPossible: "the job's state does not allow it.",
  noToken: "no token is stored for the runner (see project-runner token set).",
  unreadable: "the task list file or prompts/dev-lead.md could not be read from the default branch.",
  changed: "the item or the dev-lead prompt changed since you read it. Read the items again.",
  duplicate: "that item already has a job that is not done.",
};

export function refusedNote(control: RunnerControl, r: RunnerRefused): string {
  const what = "job" in control ? ` job ${control.job}` : "repository" in control ? ` ${control.repository}` : "";
  return `${CONTROLS[control.type]}${what}: ${REFUSALS[r.reason]}`;
}

/** Why the items could not be read. */
export const listingNote = (r: RunnerRefused): string =>
  r.reason === "invalid"
    ? "Name a Markdown file inside the repository. If it is one, the running runner is older than this app: restart project-runner from the same build."
    : `The items could not be read: ${REFUSALS[r.reason]}`;

/**
 * What to say after a control that the lanes cannot show: with the runner off, or its records unreadable,
 * "Stop all" works but the next read is refused and nothing on screen would change.
 */
export const doneNote = (control: RunnerControl | null, live: RunnerLive | null): string | null =>
  control?.type === "approve" ? "Approved and queued. It starts only while project-runner run runs."
    : control?.type === "stopAll" && live?.type !== "live" ? "Stop all is on." : null;

export const pullKey = (j: LiveJob): string | null => (j.job.pr === null ? null : `${j.job.repository}#${j.job.pr}`);

/** A merged pull request that was read in full no longer changes, so it is not asked about again. */
export const settled = (v: PullView): boolean => v.state === "merged" && !v.checksNote && !v.filesNote && v.checks.every((c) => c.state !== "pending");

export interface PullRead { view?: PullView; error?: string }
