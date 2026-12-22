import type { LedgerRow } from "./types";

/** Ledger rows still to be done: not merged, not parked, and not waiting on a person. */
const OPEN = new Set(["queued", "building", "inReview"]);

export function median(v: number[]): number | null {
  if (!v.length) return null;
  const s = [...v].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/** Linear-interpolated percentile, p in 0..1. */
export function percentile(v: number[], p: number): number | null {
  if (!v.length) return null;
  const s = [...v].sort((a, b) => a - b);
  const at = (s.length - 1) * p;
  const lo = Math.floor(at), hi = Math.ceil(at);
  return s[lo] + (s[hi] - s[lo]) * (at - lo);
}

export const MIN_HISTORY = 3;

export interface Range { low: number; mid: number; high: number }
export interface Forecast { remaining: number; basedOn: number; cost: Range | null; tokens: Range | null }

const merged = (r: LedgerRow) => r.status === "merged" || r.prState === "merged";

/** A range for a quantity over `remaining` items, from the quartiles of what finished items cost. Never a single number. */
export function rangeFor(history: number[], remaining: number): Range | null {
  if (history.length < MIN_HISTORY || remaining <= 0) return null;
  return { low: remaining * percentile(history, 0.25)!, mid: remaining * median(history)!, high: remaining * percentile(history, 0.75)! };
}

/** Forecast for the rest of the queue from what merged items cost. Needs at least three merged items with a figure.
 *  `queue` is where what remains is counted, when it differs from the history. */
export function forecast(rows: LedgerRow[], queue: LedgerRow[] = rows): Forecast {
  const done = rows.filter(merged);
  const costs = done.flatMap((r) => (typeof r.cost === "number" ? [r.cost] : []));
  const tokens = done.flatMap((r) => (typeof r.tokens === "number" ? [r.tokens] : []));
  const remaining = queue.filter((r) => OPEN.has(r.status) && !merged(r)).length;
  return { remaining, basedOn: Math.max(costs.length, tokens.length), cost: rangeFor(costs, remaining), tokens: rangeFor(tokens, remaining) };
}

export const OUTLIER_FACTOR = 2;
const REWORK = /\b(retry|retried|rework|reworked|re-?run|second attempt|failed review|review fix|fix round)\b/i;

export interface Outliers { median: number | null; items: { item: string; cost: number; times: number }[]; reworkCost: number | null; reworkItems: number }

/** Items that cost far more than the median (over twice it), and the cost of rows the ledger says were retried or reworked.
 *  The ledger has no retry column, so rework is read from the status and note text and is only as good as what was written. */
export function outliers(rows: LedgerRow[]): Outliers {
  const priced = rows.filter((r) => typeof r.cost === "number") as (LedgerRow & { cost: number })[];
  const med = priced.length >= MIN_HISTORY ? median(priced.map((r) => r.cost)) : null;
  const items = med && med > 0
    ? priced.filter((r) => r.cost > med * OUTLIER_FACTOR).map((r) => ({ item: r.item, cost: r.cost, times: r.cost / med })).sort((a, b) => b.cost - a.cost)
    : [];
  const rework = priced.filter((r) => REWORK.test(`${r.rawStatus} ${r.note}`));
  return { median: med, items, reworkCost: rework.length ? rework.reduce((a, r) => a + r.cost, 0) : null, reworkItems: rework.length };
}

export const DEFAULT_ALERT_SHARE = 80;

export interface Alert { kind: "share" | "over" | "projected"; text: string }

/** Soft alerts. They only warn: the app cannot stop a session the owner runs. `projected` is spend plus the median cost of what remains. */
export function alerts(o: { budget: number | null; spend: number | null; runCap: number | null; remaining: number; medianCost: number | null; sharePct: number }): Alert[] {
  const out: Alert[] = [];
  const { budget, spend } = o;
  if (budget && spend !== null) {
    if (spend > budget) out.push({ kind: "over", text: "Spend is over the budget." });
    else if (spend >= budget * (o.sharePct / 100)) out.push({ kind: "share", text: `Spend has reached ${Math.round((spend / budget) * 100)}% of the budget (alert at ${o.sharePct}%).` });
  }
  if (o.runCap && spend !== null && o.medianCost !== null && o.remaining > 0) {
    const projected = spend + o.remaining * o.medianCost;
    if (projected > o.runCap) out.push({ kind: "projected", text: `At the median cost per item, this run is projected to reach about $${projected.toFixed(2)}, over its $${o.runCap.toFixed(2)} cap.` });
  }
  return out;
}

/** The alert threshold as a whole percent from 1 to 100; anything else gives the default. */
export function parseShare(v: unknown): number {
  const n = Number(v);
  return Number.isInteger(n) && n >= 1 && n <= 100 ? n : DEFAULT_ALERT_SHARE;
}
