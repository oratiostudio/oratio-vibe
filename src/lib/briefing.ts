// The briefing on Home: what moved and what is stuck, from facts the app already has. No AI, and nothing is asked for it.
import { agoText } from "./cache";
import { pullChecks } from "./checks";
import { stateMark } from "./live";
import { isPrivate } from "./org";
import type { LandedAttention, LandedHow, Project } from "./types";
import type { Note } from "./watch";
import { jobsOf, jobText, type Work } from "./work";

export interface BriefChange { sha: string; title: string; when: number; how: LandedHow; attention: LandedAttention[]; verdict: "pass" | "fail" | null }
export interface Moved {
  path: string; changes: BriefChange[]; total: number; flagged: number;
  /** In seconds. Null: GitHub was never read for it. */ readTo: number | null;
  whole: boolean; current: boolean; error: string | null;
}

export const PERIODS = [{ days: 1, label: "Last 24 hours" }, { days: 7, label: "Last 7 days" }, { days: 30, label: "Last 30 days" }];
export const FIRST_PERIOD = 7;
const KEY = "pe.briefing.days";
export const loadDays = (): number => {
  try { const n = Number(localStorage.getItem(KEY)); return PERIODS.some((p) => p.days === n) ? n : FIRST_PERIOD; } catch { return FIRST_PERIOD; }
};
export const saveDays = (days: number) => { try { localStorage.setItem(KEY, String(days)); } catch { /* the choice holds until the page is left */ } };

/** Of what the saved record is asked. */
export const askedFor = (projects: Project[], notes: Record<string, Note>) =>
  projects.filter((p) => p.git && p.gh !== "no-remote").map((p) => ({ path: p.path, head: notes[p.path]?.github?.branchHead ?? null }));

const n = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** "3 changes landed, 1 needs a look". */
export const movedText = (m: Moved): string => `${n(m.total, "change")} landed${m.flagged ? `, ${m.flagged} ${m.flagged === 1 ? "needs" : "need"} a look` : ""}`;

/** Why the list of a project may lack something. "" when it holds everything since the start of the period. */
export function movedGap(m: Moved, now: number, masked: boolean): string {
  if (m.error) return `Its saved record could not be read${masked ? "" : ` (${m.error})`}.`;
  if (m.readTo === null) return "What landed was not read yet.";
  const upTo = m.current ? "" : `Read up to ${agoText(m.readTo * 1000, Math.max(now, m.readTo * 1000)).replace(/^updated /, "")}; what landed later may be missing.`;
  return [m.whole ? "" : "Part of this period was not read.", upTo].filter(Boolean).join(" ");
}

export interface Stuck { path: string | null; project: string; private: boolean; glyph: string; label: string; tone: "danger" | "attention"; text: string; /** Shown in place of `text` when that is private. */ hidden: string }

const DAY = 86_400_000;
/** A pull request nobody touched for this long. */
export const QUIET_DAYS = 7;
/** Work marked in progress in a project without a commit for this long. */
export const IDLE_DAYS = 14;
const STOPPED = new Set(["parked", "failed", "blocked"]);

/** What does not move by itself. What waits for a decision or is marked blocked is under "Needs you", and not repeated. */
export function stuck(projects: Project[], notes: Record<string, Note>, work: Work | null, everything: boolean, now: number): Stuck[] {
  const red: Stuck[] = [], still: Stuck[] = [];
  const at = new Map(projects.map((p) => [p.path, p]));
  for (const p of projects) {
    const look = notes[p.path]?.github;
    const row = (to: Stuck[], glyph: string, label: string, tone: Stuck["tone"], text: string, hidden = text) =>
      to.push({ path: p.path, project: p.name, private: isPrivate(p), glyph, label, tone, text, hidden });
    if (look?.branch === "failed") row(red, "✕", "Checks failed", "danger", "The default branch");
    for (const pr of p.prs) {
      const idle = Math.floor((now - Date.parse(pr.updatedAt)) / DAY);
      if (pullChecks(look, pr.number) === "failed") row(red, "✕", "Checks failed", "danger", `PR #${pr.number} ${pr.title}`, `PR #${pr.number}`);
      else if (idle >= QUIET_DAYS) row(still, "◌", "Quiet", "attention", `PR #${pr.number} ${pr.title}, not touched for ${idle} days`, `PR #${pr.number}, not touched for ${idle} days`);
    }
    const idle = Math.floor((now / 1000 - p.lastCommitTs) / 86_400);
    const doing = p.items.filter((i) => i.state === "partial").length;
    if (doing && p.lastCommitTs > 0 && idle >= IDLE_DAYS) row(still, "◌", "Quiet", "attention", `${n(doing, "item")} in progress, and no commit for ${idle} days`);
  }
  for (const j of jobsOf(work)) {
    const p = j.path === null ? undefined : at.get(j.path);
    if (!STOPPED.has(j.state) || (!p && !(everything && j.path === null))) continue;
    const text = `${jobText(j)}: ${stateMark(j.state).word.toLowerCase()}`;
    red.push({ path: p?.path ?? null, project: p?.name ?? j.repository, private: !p || isPrivate(p), glyph: "!", label: "Job stopped", tone: "danger", text, hidden: text });
  }
  return [...red, ...still];
}

/** What could hide something that is stuck. */
export function stuckGaps(projects: Project[], notes: Record<string, Note>, work: Work | null, useGh: boolean): string[] {
  const online = projects.filter((p) => p.git && p.gh !== "no-remote");
  const unread = online.filter((p) => p.gh !== "ok" || !notes[p.path]?.github?.whole || notes[p.path]?.githubError).length;
  return [
    ...(!useGh ? (online.length ? ["GitHub PRs is off, so pull requests and checks are not in this."] : []) : unread ? [`Pull requests or checks of ${n(unread, "project")} were not read in full.`] : []),
    ...(work?.runner.error ? ["The lead runner's jobs could not be read."] : []),
  ];
}
