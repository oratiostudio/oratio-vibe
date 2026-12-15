import { describe, expect, it } from "vitest";
import { alerts, forecast, median, outliers, parseShare, percentile } from "./forecast";
import type { LedgerRow } from "./types";

const row = (status: string, o: object = {}) => ({ item: "x", status, rawStatus: status, pr: null, prState: null, note: "", ...o }) as LedgerRow;

describe("forecast", () => {
  it("gives a range from the quartiles of merged items, never a single number", () => {
    const rows = [1, 2, 3, 4, 5].map((c) => row("merged", { cost: c, tokens: c * 1000 })).concat([row("queued"), row("building"), row("inReview"), row("parked"), row("needsDecision")]);
    const f = forecast(rows);
    expect(f.remaining).toBe(3);
    expect(f.basedOn).toBe(5);
    expect(f.cost).toEqual({ low: 6, mid: 9, high: 12 });
    expect(f.tokens?.mid).toBe(9000);
  });
  it("says nothing with fewer than three finished items or nothing left", () => {
    expect(forecast([row("merged", { cost: 1 }), row("merged", { cost: 2 }), row("queued")]).cost).toBeNull();
    expect(forecast([1, 2, 3].map((c) => row("merged", { cost: c }))).cost).toBeNull();
  });
  it("median and percentile", () => {
    expect([median([]), median([3, 1, 2]), median([1, 2, 3, 4]), percentile([1, 2, 3, 4, 5], 0.25)]).toEqual([null, 2, 2.5, 2]);
  });
});

describe("outliers and rework", () => {
  it("flags items over twice the median and totals retried rows", () => {
    const rows = [row("merged", { item: "a", cost: 1 }), row("merged", { item: "b", cost: 2 }), row("merged", { item: "c", cost: 2 }), row("merged", { item: "big", cost: 9, note: "retried after failed review" }), row("merged", { item: "fix", cost: 1, rawStatus: "merged (fix round 2)" })];
    const o = outliers(rows);
    expect(o.median).toBe(2);
    expect(o.items.map((i) => i.item)).toEqual(["big"]);
    expect(o.items[0].times).toBe(4.5);
    expect(o.reworkCost).toBe(10);
    expect(o.reworkItems).toBe(2);
  });
  it("needs history before calling anything an outlier", () => {
    expect(outliers([row("merged", { cost: 1 }), row("merged", { cost: 100 })])).toMatchObject({ median: null, items: [], reworkCost: null });
  });
});

describe("soft alerts", () => {
  const base = { budget: 100, spend: 50, runCap: null, remaining: 0, medianCost: null, sharePct: 80 };
  it("warn at the configured share, and when over", () => {
    expect(alerts(base)).toEqual([]);
    expect(alerts({ ...base, spend: 80 })[0].kind).toBe("share");
    expect(alerts({ ...base, spend: 79.9 })).toEqual([]);
    expect(alerts({ ...base, spend: 101 })[0].kind).toBe("over");
    expect(alerts({ ...base, budget: null, spend: 500 })).toEqual([]);
  });
  it("warn when the projection exceeds the run cap, and not without a median", () => {
    const a = alerts({ ...base, runCap: 60, remaining: 4, medianCost: 5 });
    expect(a.map((x) => x.kind)).toEqual(["projected"]);
    expect(a[0].text).toContain("$70.00");
    expect(alerts({ ...base, runCap: 60, remaining: 4, medianCost: null })).toEqual([]);
    expect(alerts({ ...base, runCap: 80, remaining: 4, medianCost: 5 })).toEqual([]);
  });
  it("reads the threshold as 1 to 100", () => {
    expect([parseShare("50"), parseShare(0), parseShare(101), parseShare("x"), parseShare(1.5), parseShare(null)]).toEqual([50, 80, 80, 80, 80, 80]);
  });
});
