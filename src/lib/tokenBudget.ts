import { COST_PREFIX } from "./cost";
import { ledgerTotals, plusRunner } from "./run";
import type { CostFigure, LedgerRow } from "./types";

// A token budget is a usage figure, not money, so it is not behind the cost notice or the per-project cost switch.
// It is stored under the cost prefix so "Delete every cost record" removes it with the dollar budgets.
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
const key = (path: string) => COST_PREFIX + "tokenbudget." + path;

/** Largest token budget accepted; a guard against typing errors. */
export const MAX_TOKENS = 10_000_000_000;

/** A project's token budget, or null when none is set. Only a whole number above zero counts. */
export function getTokenBudget(s: Store, path: string): number | null {
  const v = Number(s.getItem(key(path)));
  return Number.isInteger(v) && v > 0 && v <= MAX_TOKENS ? v : null;
}

/** Set a project's token budget; null or zero clears it. Returns false for anything but a whole number from 0 to the maximum. */
export function setTokenBudget(s: Store, path: string, tokens: number | null): boolean {
  if (tokens === null || tokens === 0) { s.removeItem(key(path)); return true; }
  if (!Number.isInteger(tokens) || tokens < 0 || tokens > MAX_TOKENS) return false;
  s.setItem(key(path), String(tokens));
  return true;
}

/** Parse what the owner typed: empty clears (null), commas and spaces are ignored, anything else must be a whole number from 0 up. */
export function parseTokenInput(text: string): number | null | "bad" {
  const raw = text.trim().replace(/[,\s]/g, "");
  if (raw === "") return null;
  if (!/^\d+$/.test(raw)) return "bad";
  const n = Number(raw);
  return n <= MAX_TOKENS ? n : "bad";
}

export const TOKEN_LIMIT_ERROR = "A token limit must be a whole number, zero or more.";

export interface TokenSummary { budget: number | null; spent: number | null; remaining: number | null }

/** Tokens spent are the ledger's token total, or the run's actual tokens when the ledger has none. */
export function tokenSummary(budget: number | null, rows: LedgerRow[], actual: CostFigure | null | undefined, combined: LedgerRow[] = rows): TokenSummary {
  const spent = plusRunner(ledgerTotals(rows).tokens ?? actual?.tokens ?? null, rows, combined, "tokens");
  return { budget, spent, remaining: budget !== null && spent !== null ? budget - spent : null };
}

/** A soft alert for the token budget, or null. It only warns: nothing here stops a session. */
export function tokenAlert(budget: number | null, spent: number | null, sharePct: number): string | null {
  if (!budget || spent === null) return null;
  if (spent > budget) return "Tokens used are over the token budget.";
  if (spent >= budget * (sharePct / 100)) return `Tokens used have reached ${Math.round((spent / budget) * 100)}% of the token budget (alert at ${sharePct}%).`;
  return null;
}
