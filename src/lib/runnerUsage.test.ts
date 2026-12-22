import { describe, expect, it } from "vitest";
import { latestPrice, mergeRunner, priceRunnerRows } from "./runnerUsage";
import { budgetSummary, ledgerTotals, plusRunner } from "./run";
import { tokenSummary } from "./tokenBudget";
import { forecast } from "./forecast";
import type { LedgerRow, PriceTable } from "./types";

const row = (item: string, o: Partial<LedgerRow> = {}): LedgerRow =>
  ({ item, status: "merged", rawStatus: "merged", pr: null, prState: null, note: "", cost: null, tokens: null, minutes: null, ...o });
const price = { version: 2, perMillionTokens: 10, perHour: 600, updated: "d" } as PriceTable;

describe("runner usage", () => {
  it("prices tokens only, never minutes, and gives no amount without a price table", () => {
    const rows = [row("i1", { tokens: 2_000_000, minutes: 60 }), row("i2")];
    expect(priceRunnerRows(rows, price).map((r) => r.cost)).toEqual([20, null]);
    expect(priceRunnerRows(rows, null).map((r) => r.cost)).toEqual([null, null]);
    expect(latestPrice([price, { ...price, version: 1 }])?.version).toBe(2);
    expect(latestPrice([])).toBeNull();
  });

  it("does not count a pull request twice and only fills what the session row lacks", () => {
    const session = [row("A", { pr: 1, tokens: 100, cost: 1 }), row("B", { pr: 2 }), row("C", { pr: 3, tokens: 7 })];
    const runner = [row("i1", { pr: 1, tokens: 900, minutes: 4 }), row("i2", { pr: 2, tokens: 1_000_000 }), row("i3", { pr: 3, tokens: 9 }), row("i4", { tokens: 5 })];
    const all = mergeRunner(session, runner, price);
    expect(all.map((r) => r.item)).toEqual(["A", "B", "C", "i4"]);
    expect(all[0]).toMatchObject({ tokens: 100, cost: 1, minutes: 4 });
    expect(all[1]).toMatchObject({ tokens: 1_000_000, cost: 10 });
    expect(all[2]).toMatchObject({ tokens: 7, cost: null });
    expect(session[1].tokens).toBeNull();
  });

  it("adds nothing for a pull request whose figures sit on another session row", () => {
    const session = [row("A", { pr: 1 }), row("A again", { pr: 1, tokens: 100, cost: 3 })];
    const all = mergeRunner(session, [row("i1", { pr: 1, tokens: 900 })], price);
    expect(ledgerTotals(all)).toMatchObject({ tokens: 100, cost: 3 });
  });

  it("does not count an unpriced runner job as merged work, nor add it to what remains", () => {
    const session = [row("A", { cost: 6 }), row("B", { status: "queued" })];
    const all = mergeRunner(session, [row("i1", { tokens: 5 }), row("B", { status: "building", tokens: 5 })], null);
    expect(budgetSummary(10, session, null, all)).toMatchObject({ spend: 6, merged: 1, perMerged: 6 });
    expect(forecast(all, session).remaining).toBe(1);
  });

  it("adds runner rows without usage only when there is no session ledger", () => {
    const runner = [row("i1", { status: "queued" }), row("i2", { tokens: 5 })];
    expect(mergeRunner([row("A")], runner, null).map((r) => r.item)).toEqual(["A", "i2"]);
    expect(mergeRunner([], runner, null).map((r) => r.item)).toEqual(["i1", "i2"]);
  });

  it("feeds budget, token budget and forecast, on top of a run record's figure", () => {
    const runner = [1, 2, 3].map((n) => row(`i${n}`, { pr: n, tokens: 1_000_000 }));
    const session = [row("A", { status: "queued" })];
    const all = mergeRunner(session, runner, price);
    const actual = { tokens: 500, minutes: null, cost: 4, provenance: "reported" as const };
    expect(budgetSummary(100, session, actual, all)).toMatchObject({ spend: 34, remaining: 66, merged: 3 });
    expect(tokenSummary(4_000_000, session, actual, all)).toMatchObject({ spent: 3_000_500 });
    expect(forecast(all)).toMatchObject({ remaining: 1, basedOn: 3, cost: { mid: 10 } });
    // nothing from the runner changes nothing
    expect(budgetSummary(100, session, actual, mergeRunner(session, [], price))).toEqual(budgetSummary(100, session, actual));
    expect(plusRunner(null, session, session, "cost")).toBeNull();
    expect(ledgerTotals(all).tokens).toBe(3_000_000);
  });
});
