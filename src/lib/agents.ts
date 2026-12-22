import type { AgentConfidence, AgentName, AgentRole, AgentSummary, RepoActivity } from "./types";

export const AGENT_NAMES: Record<AgentName, string> = {
  aider: "Aider", claude: "Claude", codex: "Codex", copilot: "Copilot", cursor: "Cursor", devin: "Devin", gemini: "Gemini",
};

/** A glyph and words, so confidence never depends on colour. */
export const CONFIDENCE: Record<AgentConfidence, { glyph: string; word: string; tone: "ok" | "warn" | "bad" }> = {
  high: { glyph: "●", word: "High confidence", tone: "ok" },
  medium: { glyph: "◐", word: "Medium confidence", tone: "warn" },
  low: { glyph: "○", word: "Low confidence", tone: "bad" },
};

const RANK: Record<AgentConfidence, number> = { low: 0, medium: 1, high: 2 };

export interface OrgAgent {
  agent: AgentName; role: AgentRole; confidence: AgentConfidence; repositories: string[];
  pullsOpened: number; pullsOpen: number; pullsMerged: number; pullsAbandoned: number; pullsInvolved: number;
  commits: number; branches: number; itemsDelivered: number;
}

const SUMS = ["pullsOpened", "pullsOpen", "pullsMerged", "pullsAbandoned", "pullsInvolved", "commits", "branches", "itemsDelivered"] as const;

/** Is claim `a` stronger than `b`? Authorship outranks involvement; confidence decides only within a role. */
const stronger = (a: Pick<AgentSummary, "role" | "confidence">, b: Pick<AgentSummary, "role" | "confidence">) =>
  a.role === b.role ? RANK[a.confidence] > RANK[b.confidence] : a.role === "authored";

/** One row per agent over the repositories of an org. */
export function rollUp(repos: { project: string; activity: RepoActivity }[]): OrgAgent[] {
  const by = new Map<AgentName, OrgAgent>();
  for (const { project, activity } of repos) {
    for (const s of activity.agents) {
      let o = by.get(s.agent);
      if (!o) {
        o = { agent: s.agent, role: s.role, confidence: s.confidence, repositories: [], pullsOpened: 0, pullsOpen: 0, pullsMerged: 0, pullsAbandoned: 0, pullsInvolved: 0, commits: 0, branches: 0, itemsDelivered: 0 };
        by.set(s.agent, o);
      } else if (stronger(s, o)) {
        o.role = s.role;
        o.confidence = s.confidence;
      }
      o.repositories.push(project);
      for (const k of SUMS) o[k] += s[k];
    }
  }
  return [...by.values()].sort((a, b) => b.pullsOpened - a.pullsOpened || b.commits - a.commits || a.agent.localeCompare(b.agent));
}

/** Lead time in the largest sensible unit. */
export function leadTime(secs: number | null): string {
  if (secs === null) return "—";
  if (secs < 3600) return `${Math.round(secs / 60)} min`;
  if (secs < 48 * 3600) return `${Math.round(secs / 360) / 10} h`;
  return `${Math.round(secs / 8640) / 10} d`;
}

/** Why the numbers may be short, or null when GitHub answered in full. */
export function sourceNote(a: RepoActivity): string | null {
  const local = "local commits and branches only";
  const notes: Record<string, string | null> = {
    ok: null,
    partial: "GitHub was read only partly",
    off: `GitHub PRs is off: ${local}`,
    "no-remote": `No GitHub remote: ${local}`,
    "no-gh": `gh was not found: ${local}`,
    "remote-only": "Not checked out: nothing read",
  };
  const note = a.github in notes ? notes[a.github] : `GitHub could not be read: ${local}`;
  return a.limited ? [note, "only the most recent records were read"].filter(Boolean).join("; ") : note;
}

/** A pull request's title and branch for display. Branch names are slugs of item text, so Hide private masks both. */
export function shownPull(p: { number: number; title: string; branch: string }, masked: boolean): string {
  return masked ? `PR #${p.number} — Private item` : `PR #${p.number} ${p.title} (${p.branch})`;
}

export interface Job { key: string; run: () => Promise<void> }

/** Runs reads one at a time. Each call says what is wanted now: waiting reads that are no longer wanted are dropped, and a
 * read in flight that is no longer wanted is not waited for. A key is started only once. */
export function latestReads(): (jobs: Job[]) => void {
  const started = new Set<string>();
  let waiting: Job[] = [];
  let current: { key: string } | null = null;
  const next = () => {
    const job = waiting.shift();
    const mine = job ? { key: job.key } : null;
    current = mine;
    if (!job) return;
    started.add(job.key);
    const after = () => { if (current === mine) next(); };
    job.run().then(after, after);
  };
  return (jobs) => {
    waiting = jobs.filter((j) => !started.has(j.key));
    if (!current || !jobs.some((j) => j.key === current?.key)) next();
  };
}
