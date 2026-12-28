import { titleOf } from "./format";
import type { ApprovedItem, CostFigure, HeldItem, Item, LedgerRow, LedgerStatus, PriceTable, Project, Provenance, Queue, RunRecord, UsageTotals } from "./types";

/**
 * Names the queue's entries by id, text and acceptance check. Ids are places in the scan, so after an edit the same id can be another item:
 * a changed key means the ticks no longer fit and start again.
 */
export function queueKey(p: Pick<Project, "items">, entries: { id: string }[]): string {
  const hash = new Map(p.items.map((i) => [i.id, i.doneWhen === undefined && i.bare === undefined ? i.hash : `${i.hash}:${titleOf(i)}:${i.doneWhen ?? ""}`]));
  return entries.map((e) => `${e.id}:${hash.get(e.id) ?? ""}`).join("\n");
}

/** Items of the project's queue in the owner's order, as full items. */
export function queueItems(p: Project, order: string[]): Item[] {
  const by = new Map(p.items.map((i) => [i.id, i]));
  return order.map((id) => by.get(id)).filter((i): i is Item => !!i);
}

export function moveId(order: string[], id: string, delta: -1 | 1): string[] {
  const at = order.indexOf(id);
  const to = at + delta;
  if (at < 0 || to < 0 || to >= order.length) return order;
  const next = [...order];
  [next[at], next[to]] = [next[to], next[at]];
  return next;
}

/** The first `n` ids of the order. */
export function topN(order: string[], n: number): string[] {
  return order.slice(0, Math.max(0, Math.floor(n)));
}

/**
 * The scan's queue with the stale-claim marks from a worktree snapshot. The snapshot's queue decides what is ready and what is held
 * for its own rules; holds the scan alone knows about (cross-project dependencies) are kept.
 */
export function mergeQueue(scan: Queue, snap: Queue): Queue {
  const held = new Set(snap.onHold.map((h) => h.id));
  const extra = scan.onHold.filter((h) => !held.has(h.id));
  const extraIds = new Set(extra.map((h) => h.id));
  return { ...snap, ready: snap.ready.filter((e) => !extraIds.has(e.id)), onHold: [...snap.onHold, ...extra] };
}

/** What is sent to the hand-off: the included items in the owner's order, and everything on hold. */
export function buildApproval(p: Project, order: string[], included: Set<string>): { items: ApprovedItem[]; onHold: HeldItem[] } {
  const items = queueItems(p, order)
    .filter((i) => included.has(i.id))
    .map((i) => ({ id: i.id, text: i.text, hash: i.hash, file: i.file, line: i.line, section: i.section, bare: i.bare, doneWhen: i.doneWhen }));
  const by = new Map(p.items.map((i) => [i.id, i]));
  // a stale claim the owner took back is in `items`, so it is no longer reported as held
  const taken = new Set(items.map((i) => i.id));
  const onHold = p.queue.onHold.flatMap((h) => {
    const i = by.get(h.id);
    return i && !taken.has(h.id) ? [{ id: h.id, text: titleOf(i), reason: h.reason }] : [];
  });
  return { items, onHold };
}

/**
 * Approved items whose tracker row is no longer there as approved. Ids shift between scans, so rows are
 * matched by file, text hash and, where one was approved, title and acceptance check: a row that was edited or finished no longer matches.
 */
export function changedSince(p: Project, rec: RunRecord): ApprovedItem[] {
  return rec.items.filter((a) => !p.items.some((i) => i.file === a.file && i.hash === a.hash && (a.doneWhen === undefined || i.doneWhen === a.doneWhen) && (a.bare === undefined || i.bare === a.bare)));
}

export const LEDGER_META: Record<LedgerStatus, { glyph: string; label: string; lane: "now" | "next" | "blocked" | "done" }> = {
  queued: { glyph: "○", label: "Queued", lane: "next" },
  building: { glyph: "▶", label: "Building", lane: "now" },
  inReview: { glyph: "◐", label: "In review", lane: "now" },
  merged: { glyph: "✓", label: "Merged", lane: "done" },
  parked: { glyph: "⏸", label: "Set aside", lane: "blocked" },
  blocked: { glyph: "■", label: "Blocked", lane: "blocked" },
  needsDecision: { glyph: "?", label: "Needs decision", lane: "blocked" },
  unknown: { glyph: "·", label: "Unclear", lane: "next" },
};

/** A ledger row says "in review" but its pull request is already merged (or closed): the ledger is behind. */
export function ledgerBehind(status: LedgerStatus, prState: string | null): string | null {
  if (prState === "merged" && status !== "merged") return "its pull request is already merged";
  if (prState === "closed" && status !== "parked" && status !== "merged") return "its pull request was closed";
  return null;
}

export function resumePrompt(leadPrompt: string | null, ledgerPath: string): string {
  const lead = leadPrompt ? `Follow the operating prompt \`${leadPrompt}\` in this repository.` : "Work carefully, one item at a time.";
  return `${lead} Resume the run recorded in the ledger \`${ledgerPath}\`: read it, check its branches and pull requests still exist, and continue from where each item stopped. Ask before anything outward-facing.`;
}

/** Tokens, minutes and cost recorded in a ledger. A field is null when no row states it, so an absent column shows nothing. */
export function ledgerTotals(rows: LedgerRow[]): { cost: number | null; tokens: number | null; minutes: number | null } {
  const sum = (f: (r: LedgerRow) => number | null | undefined) => {
    const v = rows.map(f).filter((n): n is number => typeof n === "number");
    return v.length ? v.reduce((a, b) => a + b, 0) : null;
  };
  return { cost: sum((r) => r.cost), tokens: sum((r) => r.tokens), minutes: sum((r) => r.minutes) };
}

/** `base` (the session ledger's total, or a run record's figure standing in for it) plus what the runner added. */
export function plusRunner(base: number | null, session: LedgerRow[], combined: LedgerRow[], key: "cost" | "tokens" | "minutes"): number | null {
  const after = ledgerTotals(combined)[key];
  const added = after === null ? 0 : after - (ledgerTotals(session)[key] ?? 0);
  return added > 0 ? (base ?? 0) + added : base;
}

export function fmtTokens(n: number): string {
  return n >= 1e6 ? `${+(n / 1e6).toFixed(2)}M` : n >= 1e3 ? `${+(n / 1e3).toFixed(1)}k` : String(n);
}

export function fmtMinutes(m: number): string {
  return m >= 60 ? `${Math.floor(m / 60)}h ${Math.round(m % 60)}m` : `${Math.round(m)}m`;
}

/** Tokens and minutes first, then cost: the dollar figure is approximate. */
export function fmtUsage(u: { cost?: number | null; tokens?: number | null; minutes?: number | null }): string {
  const out: string[] = [];
  if (typeof u.tokens === "number") out.push(`${fmtTokens(u.tokens)} tokens`);
  if (typeof u.minutes === "number") out.push(fmtMinutes(u.minutes));
  if (typeof u.cost === "number") out.push(`$${u.cost.toFixed(2)}`);
  return out.join(" · ");
}

/** What may be shown for a figure: tokens and minutes always, the dollar amount only while cost tracking is on for the project.
 *  Tokens and minutes are usage figures; cost is money and stays behind the notice and the per-project opt-in (design 9, decision 6). */
export function visibleUsage(u: { cost?: number | null; tokens?: number | null; minutes?: number | null }, costOn: boolean): { cost: number | null; tokens: number | null; minutes: number | null } {
  return { tokens: u.tokens ?? null, minutes: u.minutes ?? null, cost: costOn ? u.cost ?? null : null };
}

/** The ledger has a Cost column with at least one readable figure. */
export function hasCostFigures(rows: LedgerRow[]): boolean {
  return rows.some((r) => typeof r.cost === "number");
}

/** The ledger has a Cost, Tokens or Minutes column with at least one readable figure. */
export function hasCostColumns(rows: LedgerRow[]): boolean {
  return rows.some((r) => [r.cost, r.tokens, r.minutes].some((v) => typeof v === "number"));
}

/** A typed figure is never "measured": that label is only for what the usage reader read from logs (design 5.1). */
export function typedProvenance(p: Provenance): Provenance {
  return p === "measured" ? "reported" : p;
}

/** A figure from the form's text boxes. Null when nothing usable was typed; a box that is not a number zero or more fails the whole figure.
 *  The label is what the owner chose, except that a typed figure can never be "measured". */
export function figureFromInputs(tokens: string, minutes: string, cost: string, provenance: Provenance): CostFigure | null | "invalid" {
  const num = (t: string): number | null | "bad" => {
    const v = t.trim().replace(/[,$\s]/g, "");
    if (!v) return null;
    const n = Number(v);
    return Number.isFinite(n) && n >= 0 ? n : "bad";
  };
  const [t, m, c] = [num(tokens), num(minutes), num(cost)];
  if (t === "bad" || m === "bad" || c === "bad") return "invalid";
  if (t === null && m === null && c === null) return null;
  return { tokens: t === null ? null : Math.round(t), minutes: m, cost: c, provenance: typedProvenance(provenance) };
}

/** The ledger's totals as an actual figure. They are what the session wrote down, so they are reported, not measured. */
export function actualFromLedger(rows: LedgerRow[]): CostFigure | null {
  const t = ledgerTotals(rows);
  return t.cost === null && t.tokens === null && t.minutes === null ? null : { ...t, provenance: "reported" };
}

/** Approximate amount at a price table's prices (same rule as the Rust side). */
export function computeCost(tokens: number | null, minutes: number | null, t: PriceTable, classes?: TokenClasses | null): number {
  const time = ((minutes ?? 0) / 60) * t.perHour;
  const c = classes ?? null;
  const p = [t.perMillionInput, t.perMillionOutput, t.perMillionCacheCreation, t.perMillionCacheRead];
  // Per class only when every class has both a count and a price, so no class is silently priced at nothing; else the blended price on `tokens`.
  if (c && c.input != null && c.output != null && c.cacheCreation != null && c.cacheRead != null && p.every((v) => typeof v === "number")) {
    const n = [c.input, c.output, c.cacheCreation, c.cacheRead];
    return n.reduce((sum, k, i) => sum + (k / 1e6) * (p[i] as number), 0) + time;
  }
  return ((tokens ?? 0) / 1e6) * t.perMillionTokens + time;
}

/** The four token classes a usage log reports. */
export interface TokenClasses { input?: number | null; output?: number | null; cacheCreation?: number | null; cacheRead?: number | null }

export interface BudgetSummary { budget: number | null; spend: number | null; remaining: number | null; merged: number; perMerged: number | null }

/** Budget, spend and what is left. Spend is the ledger's recorded cost, or the run's actual cost when the ledger has none.
 *  Cost per merged item is total spend divided by merged items, so work that did not merge still counts against it. */
export function budgetSummary(budget: number | null, rows: LedgerRow[], actual: CostFigure | null | undefined, combined: LedgerRow[] = rows): BudgetSummary {
  const spend = plusRunner(ledgerTotals(rows).cost ?? actual?.cost ?? null, rows, combined, "cost");
  // `combined` starts with the ledger's own rows. A runner row added after them counts only with an amount, so that
  // unpriced jobs do not lower the cost per merged item.
  const merged = combined.filter((r, i) => (r.status === "merged" || r.prState === "merged") && (i < rows.length || r.cost !== null)).length;
  return {
    budget, spend, merged,
    remaining: budget !== null && spend !== null ? budget - spend : null,
    perMerged: spend !== null && merged > 0 ? spend / merged : null,
  };
}

/** A run's actual figure from a tool's usage log. Tokens are measured and exclude cache reads (kept separately, with the other classes). The amount, when a
 *  price table exists, is tokens at those prices: approximate, but derived from measured tokens only. */
export function actualFromUsage(u: UsageTotals, price: PriceTable | null): CostFigure | null {
  const tokens = u.input + u.output + u.cacheCreation;
  if (u.messages === 0) return null;
  const classes = { input: u.input, output: u.output, cacheCreation: u.cacheCreation, cacheRead: u.cacheRead };
  return { tokens, minutes: null, cost: price ? computeCost(tokens, null, price, classes) : null, provenance: "measured", ...classes };
}

/** How a session's state reads on screen. A state the app does not know is shown as such, not guessed. */
export function sessionState(s: { status: string; waitingFor: string | null }): { label: string; tone: "work" | "idle" | "need" | "unknown" } {
  switch (s.status) {
    case "busy": return { label: "working", tone: "work" };
    case "idle": return { label: "idle", tone: "idle" };
    case "waiting": return { label: s.waitingFor ? `waiting for you: ${s.waitingFor}` : "waiting for you", tone: "need" };
    default: return { label: "state unknown", tone: "unknown" };
  }
}

/** The table an amount for this record is computed with: the one saved on the record when it has one (so "uses price table vN" stays true), else the latest. */
export function priceForRecord(saved: PriceTable | null | undefined, latest: PriceTable | null): PriceTable | null {
  return saved ?? latest;
}

/** One line when a newer table exists than the one the record keeps; null otherwise, and no versions while amounts are hidden. */
export function newerPriceNote(saved: { version: number } | null | undefined, latest: { version: number } | null, hidden: boolean): string | null {
  if (!saved || !latest || latest.version <= saved.version) return null;
  return hidden ? "A newer price table exists; this run keeps its saved one." : `A newer price table (v${latest.version}) exists; this run keeps v${saved.version}.`;
}
