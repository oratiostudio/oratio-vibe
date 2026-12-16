import { describe, expect, it } from "vitest";
import { COST_PREFIX, forgetCostData } from "./cost";
import { getTokenBudget, MAX_TOKENS, parseTokenInput, setTokenBudget, tokenAlert, tokenSummary } from "./tokenBudget";
import type { LedgerRow } from "./types";

const mem = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k), key: (i: number) => [...m.keys()][i] ?? null, get length() { return m.size; } }; };
const row = (tokens: number | null): LedgerRow => ({ tokens } as unknown as LedgerRow);

describe("token budget storage", () => {
  it("stores whole numbers per project under the cost prefix and clears on null or zero", () => {
    const s = mem();
    expect(getTokenBudget(s, "/a")).toBeNull();
    expect(setTokenBudget(s, "/a", 500000)).toBe(true);
    expect(getTokenBudget(s, "/a")).toBe(500000);
    expect(getTokenBudget(s, "/b")).toBeNull();
    expect([...Array(s.length).keys()].every((i) => s.key(i)!.startsWith(COST_PREFIX))).toBe(true);
    expect(setTokenBudget(s, "/a", 0)).toBe(true);
    expect(getTokenBudget(s, "/a")).toBeNull();
  });
  it("refuses fractions, negatives and absurd values", () => {
    const s = mem();
    expect(setTokenBudget(s, "/a", 1.5)).toBe(false);
    expect(setTokenBudget(s, "/a", -1)).toBe(false);
    expect(setTokenBudget(s, "/a", MAX_TOKENS + 1)).toBe(false);
    expect(getTokenBudget(s, "/a")).toBeNull();
  });
  it("is removed by deleting every cost record", () => {
    const s = mem();
    setTokenBudget(s, "/a", 1000);
    forgetCostData(s);
    expect(getTokenBudget(s, "/a")).toBeNull();
  });
  it("parses typed input", () => {
    expect(parseTokenInput("")).toBeNull();
    expect(parseTokenInput(" 1,500,000 ")).toBe(1500000);
    expect(parseTokenInput("1.5")).toBe("bad");
    expect(parseTokenInput("-3")).toBe("bad");
    expect(parseTokenInput("abc")).toBe("bad");
    expect(parseTokenInput(String(MAX_TOKENS + 1))).toBe("bad");
  });
});

describe("token summary", () => {
  it("uses ledger tokens, else the run's actual tokens, else unknown", () => {
    expect(tokenSummary(1000, [row(300), row(200), row(null)], { tokens: 9, minutes: null, cost: null, provenance: "reported" })).toEqual({ budget: 1000, spent: 500, remaining: 500 });
    expect(tokenSummary(1000, [row(null)], { tokens: 400, minutes: null, cost: null, provenance: "reported" }).spent).toBe(400);
    expect(tokenSummary(1000, [], null)).toEqual({ budget: 1000, spent: null, remaining: null });
    expect(tokenSummary(null, [row(5)], null)).toEqual({ budget: null, spent: 5, remaining: null });
    expect(tokenSummary(100, [row(150)], null).remaining).toBe(-50);
  });
});

describe("token alert", () => {
  it("stays quiet below the alert share, warns at it and over the budget", () => {
    expect(tokenAlert(1000, 799, 80)).toBeNull();
    expect(tokenAlert(1000, 800, 80)).toContain("80%");
    expect(tokenAlert(1000, 1000, 80)).toContain("100%");
    expect(tokenAlert(1000, 1001, 80)).toContain("over the token budget");
  });
  it("says nothing without a budget or without spend", () => {
    expect(tokenAlert(null, 500, 80)).toBeNull();
    expect(tokenAlert(1000, null, 80)).toBeNull();
    expect(tokenAlert(1000, 0, 80)).toBeNull();
  });
});
