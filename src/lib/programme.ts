import { titleOf } from "./format";
import type { Ledger, OnHold, PriceTable, Programme, Project, RunRecord } from "./types";
import { ledgerTotals, plusRunner } from "./run";
import { mergeRunner } from "./runnerUsage";
import { isPrivate, shown } from "./org";

export type LogKind = "decision" | "blocked" | "parked";
/** One line of the decision and risk log. `ageSecs` is how long the file it came from has been unchanged: rows carry no date. */
export interface LogEntry { project: string; path: string; kind: LogKind; text: string; ageSecs: number | null; source: "ledger" | "roadmap" | "runner" }

export interface Rollup {
  programme: Programme;
  found: number;
  missing: string[];
  stuck: number;
  decisions: number;
  oldestDecisionSecs: number | null;
  log: LogEntry[];
  /** Projects counted in the amounts: those with cost tracking on. */
  costProjects: number;
  spend: number | null;
  budget: number | null;
  remaining: number | null;
}

const KIND_ORDER: Record<LogKind, number> = { decision: 0, blocked: 1, parked: 2 };

/** Roll a programme up from what the app already read. Amounts come only from projects with cost tracking on, and only when `showAmounts`. */
export function rollup(
  prog: Programme,
  projects: Record<string, Project | undefined>,
  ledgers: Record<string, Ledger[] | undefined>,
  runs: Record<string, RunRecord | null | undefined>,
  costOn: (path: string) => boolean,
  showAmounts: boolean,
  now: number,
  runner: Record<string, Ledger | null | undefined> = {},
  price: PriceTable | null = null,
): Rollup {
  const log: LogEntry[] = [];
  const missing: string[] = [];
  let found = 0, costProjects = 0;
  let spend: number | null = null;
  // two checkouts of one repository share the runner's ledger, which counts once, against the ledgers of both
  const shared = new Map<string, { project: string; path: string; jobs: Ledger["rows"]; session: Ledger["rows"]; cost: boolean }>();
  for (const path of prog.projects) {
    const p = projects[path];
    if (!p) { missing.push(path); continue; }
    found++;
    const ls = (ledgers[path] ?? []).filter((l) => l.parsed);
    for (const l of ls) {
      const age = l.modified ? Math.max(0, now - l.modified) : null;
      for (const r of l.rows) {
        const kind: LogKind | null = r.status === "needsDecision" ? "decision" : r.status === "blocked" ? "blocked" : r.status === "parked" ? "parked" : null;
        if (kind) log.push({ project: p.name, path, kind, text: r.item, ageSecs: age, source: "ledger" });
      }
    }
    const session = ls.flatMap((l) => l.rows);
    const theirs = runner[path];
    if (theirs) {
      const s = shared.get(theirs.path) ?? { project: p.name, path, jobs: theirs.rows, session: [], cost: false };
      s.session.push(...session);
      s.cost ||= costOn(path);
      shared.set(theirs.path, s);
    }
    for (const it of p.items.filter((i) => i.state === "blocked" && i.kind !== "codeTodo")) {
      log.push({ project: p.name, path, kind: "blocked", text: titleOf(it), ageSecs: null, source: "roadmap" });
    }
    if (costOn(path)) {
      costProjects++;
      const fromLedgers = ls.map((l) => ledgerTotals(l.rows).cost).filter((c): c is number => c !== null);
      const own = fromLedgers.length ? fromLedgers.reduce((a, b) => a + b, 0) : runs[path]?.actual?.cost ?? null;
      if (own !== null) spend = (spend ?? 0) + own;
    }
  }
  for (const { project, path, jobs, session, cost } of shared.values()) {
    for (const r of jobs) {
      if (r.pr !== null && session.some((s) => s.pr === r.pr)) continue;
      const kind: LogKind | null = r.status === "needsDecision" ? "decision" : r.status === "blocked" ? "blocked" : r.status === "parked" ? "parked" : null;
      if (kind) log.push({ project, path, kind, text: r.item, ageSecs: null, source: "runner" });
    }
    const added = cost ? plusRunner(null, session, mergeRunner(session, jobs, price), "cost") : null;
    if (added !== null) spend = (spend ?? 0) + added;
  }
  log.sort((a, b) => KIND_ORDER[a.kind] - KIND_ORDER[b.kind] || (b.ageSecs ?? -1) - (a.ageSecs ?? -1) || a.project.localeCompare(b.project));
  const decisions = log.filter((e) => e.kind === "decision");
  const amounts = showAmounts && costProjects > 0;
  const budget = amounts ? prog.budgetUsd ?? null : null;
  const shownSpend = amounts ? spend : null;
  return {
    programme: prog, found, missing, stuck: log.length - decisions.length, decisions: decisions.length,
    oldestDecisionSecs: decisions.reduce<number | null>((m, e) => (e.ageSecs !== null && (m === null || e.ageSecs > m) ? e.ageSecs : m), null),
    log, costProjects, spend: shownSpend, budget, remaining: budget !== null && shownSpend !== null ? budget - shownSpend : null,
  };
}

/** Move the items held by cross-project dependencies out of `ready` and into `onHold`. Never un-holds anything. */
export function applyHolds(p: Project, holds: OnHold[]): Project {
  const have = new Set(p.queue.onHold.map((h) => h.id));
  const add = holds.filter((h) => !have.has(h.id));
  if (!add.length) return p;
  const ids = new Set(add.map((h) => h.id));
  return { ...p, queue: { ...p.queue, ready: p.queue.ready.filter((e) => !ids.has(e.id)), onHold: [...p.queue.onHold, ...add] } };
}

/** The log as the screen may show it: with "Hide private" on, the text of a private repository's rows is masked. */
export const maskLog = (log: LogEntry[], projects: Record<string, Project | undefined>, hidePrivate: boolean): LogEntry[] =>
  log.map((e) => {
    const p = projects[e.path];
    return { ...e, project: hidePrivate && (!p || isPrivate(p)) ? "Private project" : e.project, text: shown({ text: e.text, private: !p || isPrivate(p) }, hidePrivate) };
  });

export function fmtAge(secs: number | null): string {
  if (secs === null) return "age unknown";
  const d = Math.floor(secs / 86400);
  if (d >= 1) return `${d}d`;
  const h = Math.floor(secs / 3600);
  return h >= 1 ? `${h}h` : "under 1h";
}
