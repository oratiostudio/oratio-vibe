import type { LedgerRow, PriceTable } from "./types";
import { computeCost } from "./run";

/** The lead runner's rows with their tokens priced. The runner writes no dollar figure, so without a price table (or with cost
 *  tracking off, when the caller passes none) there is no amount. Agent minutes are not priced: the hourly price is for the
 *  owner's own time. */
export function priceRunnerRows(rows: LedgerRow[], price: PriceTable | null): LedgerRow[] {
  return rows.map((r) => ({ ...r, cost: price && typeof r.tokens === "number" ? computeCost(r.tokens, null, price) : null }));
}

/** The session ledger's rows with the runner's added, so one job is never counted twice. A runner row whose pull request the
 *  session ledger already has only fills the figures that row lacks. Other runner rows are added after; when the session
 *  ledger has rows, only those with usage, since its queue already says what remains. */
export function mergeRunner(session: LedgerRow[], runner: LedgerRow[], price: PriceTable | null): LedgerRow[] {
  const out = session.map((r) => ({ ...r }));
  const filled = new Set<LedgerRow>();
  const extra: LedgerRow[] = [];
  for (const r of priceRunnerRows(runner, price)) {
    const at = r.pr === null ? undefined : out.find((s) => s.pr === r.pr && !filled.has(s));
    if (!at) {
      if (!session.length || r.tokens != null || r.minutes != null) extra.push(r);
      continue;
    }
    filled.add(at);
    // Another row for the same pull request (a second ledger) may hold the figures: then the runner adds nothing, since
    // it may be the same spend. An amount is also left out where any of those rows records tokens of its own.
    const held = (k: "cost" | "tokens" | "minutes") => session.some((s) => s.pr === r.pr && s[k] != null);
    if (!held("cost") && !held("tokens")) at.cost = r.cost;
    if (!held("tokens")) at.tokens = r.tokens;
    if (!held("minutes")) at.minutes = r.minutes;
  }
  return [...out, ...extra];
}

/** The newest version of the price table. */
export function latestPrice(history: PriceTable[]): PriceTable | null {
  return history.reduce<PriceTable | null>((a, b) => (!a || b.version > a.version ? b : a), null);
}
