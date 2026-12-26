// Where a project's work stands, as `project_core::graph` works it out from the scan, GitHub, the sessions and the runner's jobs.
import { names, unblocks, waitsFor } from "./depends";
import { itemView, PRIVATE_BRANCH } from "./board";
import { CHECK_STATES, type CheckState, type GithubLook } from "./checks";
import { stateMark, type Mark } from "./live";
import { jobsOf, sessionsOf, type Work } from "./work";
import type { Project, Sel, Session, State } from "./types";
import type { Note } from "./watch";

export type Place = "approve" | "build" | "pullOpen" | "checks" | "review" | "merge";

export type Sign = {
  /** Null when it does not say: a job that stopped at a step the runner does not name, or a row that cannot start. */
  place: Place | null;
  by: "number" | "title" | "branch" | "words" | null;
} & (
  | { from: "row"; state: State; waits: boolean; reason: string | null }
  | { from: "branch"; name: string; worktree: boolean; runner: boolean }
  | { from: "pull"; number: number; draft: boolean; checks: CheckState }
  | { from: "merged"; number: number; branch: CheckState }
  | ({ from: "session" } & Pick<Session, "branch" | "pid" | "name" | "status" | "waitingFor">)
  | { from: "job"; id: number; state: string; pr: number | null; /** The state a stopped job was in before it stopped. */ stoppedAt?: string | null }
);

export interface Piece { /** Stays the same from scan to scan. */ key: string; /** In the scan the graph was made from. */ itemId: string | null; place: Place | null; signs: Sign[] }
export interface Graph { pieces: Piece[]; held: number; oldBranches: number }
export interface Given { project: Project; look: GithubLook | null; sessions: Session[]; jobs: { id: number; state: string; pr: number | null; stoppedAt: string | null }[] }

export const STEPS: { id: Exclude<Place, "pullOpen">; label: string; what: string }[] = [
  { id: "approve", label: "Approve", what: "Ready to start, or waits for another item" },
  { id: "build", label: "Build", what: "A branch, a session or a draft pull request" },
  { id: "checks", label: "Checks", what: "Pull request open, checks running or failed" },
  { id: "review", label: "Review", what: "Pull request open, nothing left to check" },
  { id: "merge", label: "Merge", what: "Merged, default branch not green yet" },
];
export const PLACE_WORDS: Record<Place, string> = { approve: "Approve", build: "Build", pullOpen: "Pull request open", checks: "Checks", review: "Review", merge: "Merge" };

export const given = (p: Project, look: GithubLook | null | undefined, work: Work | null | undefined): Given => ({
  project: p, look: look ?? null, sessions: sessionsOf(work, p.path),
  jobs: jobsOf(work).filter((j) => j.path === p.path).map(({ id, state, pr, stoppedAt }) => ({ id, state, pr, stoppedAt: stoppedAt ?? null })),
});

const SESSIONS: Record<Session["status"], Mark> = {
  busy: { glyph: "▶", word: "working", tone: "warn" },
  waiting: { glyph: "✋", word: "waits for you", tone: "warn" },
  idle: { glyph: "○", word: "idle", tone: "idle" },
  unknown: { glyph: "?", word: "state unknown", tone: "idle" },
};
const DEFAULT_BRANCH: Record<CheckState, string> = { ...Object.fromEntries(Object.entries(CHECK_STATES).map(([k, m]) => [k, m.word])) as Record<CheckState, string>, passed: "checks not known with this merge" };

export interface Line extends Mark { what: string }

/** One sign in words, with nothing private in it when masked. `place` is where the piece stands. */
export function signLine(s: Sign, place: Place | null, masked: boolean): Line {
  // a branch or a session goes on beside a pull request; only these report a step of their own
  const differs = s.place && s.place !== place && (s.from === "pull" || s.from === "job") ? `, which would be ${PLACE_WORDS[s.place]}` : "";
  const guess = s.by === "words" ? " (matched by its words)" : "";
  switch (s.from) {
    case "row":
      if (s.waits) return { what: "Task list", glyph: "‖", word: masked || !s.reason ? "waits for another item" : s.reason, tone: "idle" };
      if (s.state === "done") return { what: "Task list", glyph: "✓", word: "marked done", tone: "idle" };
      // not ready to start: the queue says why, in words that can name a branch
      if (s.place === null) return { what: "Task list", glyph: "‖", word: masked || !s.reason ? "not ready to start" : s.reason, tone: "idle" };
      return { what: "Task list", glyph: s.state === "partial" ? "◐" : "○", word: s.state === "partial" ? "marked in progress" : "ready to start", tone: "idle" };
    case "branch": {
      const what = s.runner ? "Runner branch" : "Branch";
      return { what: masked ? what : `${what} ${s.name}`, glyph: "⑂", word: `${s.worktree ? "has a worktree" : "exists"}${guess}`, tone: "idle" };
    }
    case "pull": {
      const m = CHECK_STATES[s.checks];
      return { ...m, what: `PR #${s.number}${s.draft ? ", draft" : ""}`, word: `${m.word}${differs}${guess}` };
    }
    case "merged":
      return { what: `PR #${s.number}, merged`, ...CHECK_STATES[s.branch], ...(s.branch === "passed" ? CHECK_STATES.unknown : {}), word: `default branch: ${DEFAULT_BRANCH[s.branch]}` };
    case "session": {
      const m = SESSIONS[s.status] ?? SESSIONS.unknown;
      return { ...m, what: masked || !s.name ? "Session" : `Session ${s.name}`, word: s.waitingFor && !masked ? `${m.word}: ${s.waitingFor}` : m.word };
    }
    case "job": {
      const m = stateMark(s.state);
      return { ...m, what: `Runner job ${s.id}`, word: `${m.word.toLowerCase()}${!s.place ? ", step not known" : s.stoppedAt ? `, stopped at ${PLACE_WORDS[s.place]}` : differs}` };
    }
  }
}

export interface PieceView { tag: string | null; title: string; lines: Line[]; /** What a click opens, when there is something. */ sel: Sel | null }

/** `p` is the scan the graph was made from. */
export function pieceView(p: Project, x: Piece, masked: boolean): PieceView {
  const item = x.itemId === null ? undefined : p.items.find((i) => i.id === x.itemId);
  const work = x.signs.filter((s) => s.from !== "row");
  if (x.itemId !== null) {
    const v = item && itemView(item, masked);
    // "ready to start" says nothing once there is work on it, unless that is still what places it
    const signs = x.signs.filter((s) => s.from !== "row" || !work.length || s.waits || (s.place !== null && s.place === x.place));
    const on = waitsFor(p, x.itemId), next = unblocks(p, x.itemId).map((u) => u.item);
    const lines = signs.map((s) => {
      const l = signLine(s, x.place, masked);
      // a reason that names another project says more than the names here
      const here = s.from === "row" && s.waits && (!s.reason || s.reason.startsWith("depends on a held item"));
      return here && on.length ? { ...l, word: `waits for ${names(on, masked)}` } : l;
    });
    if (next.length) lines.push({ what: "Unblocks", glyph: "→", word: names(next, masked), tone: "idle" });
    return { tag: v?.tag ?? null, title: v?.rest ?? "An item", lines, sel: { t: "item", id: x.itemId } };
  }
  const lines = work.map((s) => signLine(s, x.place, masked));
  const pull = work.find((s) => s.from === "pull" || s.from === "merged");
  if (pull) {
    const open = p.prs.find((o) => o.number === pull.number);
    return { tag: `#${pull.number}`, title: masked ? "Private item" : open?.title ?? "Merged pull request", lines, sel: open ? { t: "pr", n: pull.number } : null };
  }
  const branch = work.find((s) => s.from === "branch");
  const session = work.find((s) => s.from === "session");
  const name = branch?.name ?? session?.branch;
  if (branch || (name && name !== p.defaultBranch)) {
    return { tag: null, title: masked ? PRIVATE_BRANCH : name!, lines, sel: p.branches.some((b) => b.name === name) ? { t: "branch", name: name! } : null };
  }
  if (session) return { tag: null, title: session.branch ? "Session on the default branch" : "Session, branch not known", lines, sel: null };
  return { tag: null, title: "Runner job, item not known", lines, sel: null };
}

/** The most `gh` lists in a scan. */
const MOST_PULLS = 40;

/** What of GitHub is off, missing or failed, so that an empty step is not read as "nothing there". */
export function githubNotes(p: Pick<Project, "gh" | "prs" | "git">, note: Pick<Note, "githubError" | "github"> | undefined, masked: boolean): string[] {
  const off: Record<string, string> = {
    off: "“GitHub PRs” is off, so pull requests, checks and merges are not known.",
    unread: "GitHub is not read yet, so pull requests, checks and merges are not known.",
    "no-remote": "This project has no GitHub address, so it has no pull requests to show.",
    "no-gh": "The gh command was not found, so pull requests, checks and merges are not known.",
  };
  if (!p.git) return ["This folder has no git history, so it has no branches or pull requests to show."];
  if (p.gh !== "ok") return [off[p.gh] ?? `⚠ Pull requests could not be read${masked ? "" : ` (${p.gh})`}.`];
  return [
    note?.githubError ? "⚠ GitHub could not be read again. What is shown of it is from before." : note?.github ? (note.github.whole ? "" : "⚠ Not all checks and merges were read.") : "Checks and merges are not read yet.",
    p.prs.length >= MOST_PULLS ? `Only the ${MOST_PULLS} newest open pull requests are read.` : "",
  ].filter(Boolean);
}

/** The first ones of a step, and the one that has the keyboard wherever it stands. */
export const inSight = (pieces: Piece[], most: number, keep: string | null): Piece[] => pieces.filter((x, n) => n < most || x.key === keep);

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** What is left out on purpose. */
export function leftOut(g: Graph): string[] {
  return [
    g.held ? `${count(g.held, "item is", "items are")} on hold for another reason than waiting for an item. Hand to agent says why.` : "",
    g.oldBranches ? `${count(g.oldBranches, "older branch is", "older branches are")} tied to no item. Branches & PRs lists ${g.oldBranches === 1 ? "it" : "them"}.` : "",
  ].filter(Boolean);
}
