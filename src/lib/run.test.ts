import { describe, expect, it } from "vitest";
import { typedProvenance, mergeQueue, actualFromLedger, actualFromUsage, budgetSummary, computeCost, buildApproval, figureFromInputs, changedSince, fmtUsage, hasCostColumns, hasCostFigures, ledgerBehind, ledgerTotals, visibleUsage, moveId, queueKey, resumePrompt, topN, priceForRecord, newerPriceNote } from "./run";
import type { Project, RunRecord } from "./types";

const it_ = (id: string, text: string, hash: string, file = "R.md", line = 1) => ({ id, text, hash, file, line, section: "S", state: "todo", kind: "checkbox", refs: [], tag: null });
const proj = {
  items: [it_("i0", "One", "h0"), it_("i1", "Two", "h1"), it_("i2", "Held", "h2"), it_("i3", "Three", "h3")],
  queue: { ready: [{ id: "i0", hash: "h0" }, { id: "i1", hash: "h1" }, { id: "i3", hash: "h3" }], onHold: [{ id: "i2", reason: "marked blocked" }] },
} as unknown as Project;

describe("run helpers", () => {
  it("moves an id one step and stops at the ends", () => {
    expect(moveId(["a", "b", "c"], "b", -1)).toEqual(["b", "a", "c"]);
    expect(moveId(["a", "b", "c"], "c", 1)).toEqual(["a", "b", "c"]);
    expect(moveId(["a", "b", "c"], "a", -1)).toEqual(["a", "b", "c"]);
    expect(moveId(["a"], "zzz", 1)).toEqual(["a"]);
  });

  it("names queue entries by text, so swapped rows do not keep each other's ticks", () => {
    const swapped = { items: proj.items.map((i) => (i.id === "i0" ? { ...i, hash: "h1" } : i.id === "i1" ? { ...i, hash: "h0" } : i)) };
    const { ready } = proj.queue;
    expect(queueKey(proj, ready)).toBe(queueKey({ items: proj.items.map((i) => ({ ...i })) }, ready));
    expect(queueKey(swapped, ready)).not.toBe(queueKey(proj, ready));
  });

  it("takes the top n", () => {
    expect(topN(["a", "b", "c"], 2)).toEqual(["a", "b"]);
    expect(topN(["a", "b"], 9)).toEqual(["a", "b"]);
    expect(topN(["a", "b"], -3)).toEqual([]);
  });

  it("builds an approval in the owner's order with the held items beside it", () => {
    const a = buildApproval(proj, ["i3", "i0", "i1"], new Set(["i3", "i1"]));
    expect(a.items.map((i) => i.id)).toEqual(["i3", "i1"]);
    expect(a.items[0]).toEqual({ id: "i3", text: "Three", hash: "h3", file: "R.md", line: 1, section: "S" });
    expect(a.onHold).toEqual([{ id: "i2", text: "Held", reason: "marked blocked" }]);
  });

  it("notices a row that changed since approval even when ids moved", () => {
    const rec = { items: [{ id: "i9", text: "One", hash: "h0", file: "R.md", line: 1, section: "" }, { id: "i8", text: "Old", hash: "zz", file: "R.md", line: 2, section: "" }] } as unknown as RunRecord;
    expect(changedSince(proj, rec).map((i) => i.text)).toEqual(["Old"]);
  });

  it("flags a ledger that is behind its pull request", () => {
    expect(ledgerBehind("inReview", "merged")).toMatch(/merged/);
    expect(ledgerBehind("merged", "merged")).toBeNull();
    expect(ledgerBehind("building", "closed")).toMatch(/closed/);
    expect(ledgerBehind("parked", "closed")).toBeNull();
    expect(ledgerBehind("inReview", "open")).toBeNull();
    expect(ledgerBehind("inReview", null)).toBeNull();
  });

  it("writes a resume prompt", () => {
    expect(resumePrompt("prompts/dev-lead.md", "build-log/A_RUN.md")).toContain("`prompts/dev-lead.md`");
    expect(resumePrompt(null, "L.md")).toContain("`L.md`");
  });
});

describe("ledger usage", () => {
  const row = (o: object) => ({ item: "x", status: "merged", rawStatus: "merged", pr: null, prState: null, note: "", ...o }) as never;
  it("totals only what rows state, and shows nothing when no column exists", () => {
    expect(ledgerTotals([row({}), row({})])).toEqual({ cost: null, tokens: null, minutes: null });
    expect(fmtUsage(ledgerTotals([row({})]))).toBe("");
    const t = ledgerTotals([row({ tokens: 1_200_000, minutes: 45, cost: 1.5 }), row({ tokens: 300_000, minutes: 30, cost: null })]);
    expect(t).toEqual({ cost: 1.5, tokens: 1_500_000, minutes: 75 });
    expect(fmtUsage(t)).toBe("1.5M tokens · 1h 15m · $1.50");
  });
});

describe("run cost figures", () => {
  it("reads the form, refuses bad numbers, and treats an empty form as nothing", () => {
    expect(figureFromInputs("1,200", " 30 ", "$4.5", "estimated")).toEqual({ tokens: 1200, minutes: 30, cost: 4.5, provenance: "estimated" });
    expect(figureFromInputs("", "", "", "estimated")).toBeNull();
    expect(figureFromInputs("12", "-3", "", "estimated")).toBe("invalid");
    expect(figureFromInputs("abc", "", "", "reported")).toBe("invalid");
  });
  it("labels ledger totals as reported", () => {
    const r = (o: object) => ({ item: "x", status: "merged", rawStatus: "", pr: null, prState: null, note: "", ...o }) as never;
    expect(actualFromLedger([r({})])).toBeNull();
    expect(actualFromLedger([r({ tokens: 5, cost: 1 }), r({ tokens: 7 })])).toEqual({ tokens: 12, minutes: null, cost: 1, provenance: "reported" });
  });
});

describe("price table", () => {
  it("prices tokens per million and minutes per hour", () => {
    const t = { version: 1, perMillionTokens: 10, perHour: 60, updated: "d" };
    expect(computeCost(2_000_000, 30, t)).toBeCloseTo(50);
    expect(computeCost(null, null, t)).toBe(0);
  });
});

describe("budget summary", () => {
  const r = (o: object) => ({ item: "x", status: "queued", rawStatus: "", pr: null, prState: null, note: "", ...o }) as never;
  it("works out remaining and cost per merged item from the ledger", () => {
    const rows = [r({ status: "merged", cost: 2 }), r({ status: "merged", cost: 4 }), r({ status: "building", cost: 6 })];
    expect(budgetSummary(20, rows, null)).toEqual({ budget: 20, spend: 12, remaining: 8, merged: 2, perMerged: 6 });
    expect(budgetSummary(10, rows, null).remaining).toBe(-2);
  });
  it("falls back to the run's actual cost, and says nothing it does not know", () => {
    const actual = { tokens: null, minutes: null, cost: 9, provenance: "reported" } as const;
    expect(budgetSummary(null, [r({})], actual)).toEqual({ budget: null, spend: 9, remaining: null, merged: 0, perMerged: null });
    expect(budgetSummary(50, [r({})], null)).toEqual({ budget: 50, spend: null, remaining: null, merged: 0, perMerged: null });
  });
});

describe("usage log figure", () => {
  const u = { input: 10, output: 70, cacheCreation: 200, cacheRead: 2000, messages: 2, sessions: 1, filesSkipped: 0 };
  it("is measured, leaves out cache reads, and prices only when a table exists", () => {
    expect(actualFromUsage(u, null)).toEqual({ tokens: 280, minutes: null, cost: null, provenance: "measured", input: 10, output: 70, cacheCreation: 200, cacheRead: 2000 });
    const f = actualFromUsage(u, { version: 1, perMillionTokens: 1_000_000, perHour: 0, updated: "d" });
    expect(f?.cost).toBeCloseTo(280);
  });
  it("keeps the four classes beside the sum, and a typed figure has none", () => {
    const f = actualFromUsage(u, null);
    expect(f?.tokens).toBe((f?.input ?? 0) + (f?.output ?? 0) + (f?.cacheCreation ?? 0));
    expect(f?.cacheRead).toBe(2000);
    const typed = figureFromInputs("280", "", "", "measured");
    expect(typed).toMatchObject({ tokens: 280, provenance: "reported" });
    expect(typed).not.toHaveProperty("input");
    expect(typed).not.toHaveProperty("cacheRead");
  });
  it("prices each class at its own price when all counts and prices exist, else the blended price", () => {
    const blended = { version: 1, perMillionTokens: 1_000_000, perHour: 0, updated: "d" };
    const perClass = { ...blended, perMillionInput: 1e6, perMillionOutput: 2e6, perMillionCacheCreation: 3e6, perMillionCacheRead: 0.5e6 };
    // 10*1 + 70*2 + 200*3 + 2000*0.5 = 1750 (cache reads included at their own price)
    expect(actualFromUsage(u, perClass)?.cost).toBeCloseTo(1750);
    // no per-class prices: blended on tokens (280), as before
    expect(actualFromUsage(u, blended)?.cost).toBeCloseTo(280);
    // a missing class price falls back instead of pricing that class at nothing
    expect(actualFromUsage(u, { ...perClass, perMillionCacheRead: null })?.cost).toBeCloseTo(280);
    // counts without the classes (a typed figure) use the blended price
    expect(computeCost(280, null, perClass)).toBeCloseTo(280);
    expect(computeCost(280, 60, { ...perClass, perHour: 5 }, { input: 10, output: 70, cacheCreation: 200, cacheRead: 2000 })).toBeCloseTo(1755);
  });
  it("is nothing when the log holds no messages in the window", () => {
    expect(actualFromUsage({ ...u, messages: 0 }, null)).toBeNull();
  });
});

describe("prompts work with any AI tool", () => {
  it("name no tool", async () => {
    const { projectPrompt, taskPrompt } = await import("./format");
    const p = { name: "app", sources: ["ROADMAP.md"] } as never;
    const it = { text: "Add export", file: "ROADMAP.md", line: 4, section: "Phase 1" } as never;
    for (const t of [projectPrompt(p), taskPrompt(p, it)]) {
      expect(t.toLowerCase()).not.toMatch(/claude|codex|copilot|gemini|grok|cursor|chatgpt|openai|anthropic/);
    }
  });
});

describe("session state", () => {
  it("reads each state, and does not guess an unknown one", async () => {
    const { sessionState } = await import("./run");
    expect(sessionState({ status: "busy", waitingFor: null })).toEqual({ label: "working", tone: "work" });
    expect(sessionState({ status: "idle", waitingFor: null }).tone).toBe("idle");
    expect(sessionState({ status: "waiting", waitingFor: "approve a command" })).toEqual({ label: "waiting for you: approve a command", tone: "need" });
    expect(sessionState({ status: "waiting", waitingFor: null }).label).toBe("waiting for you");
    expect(sessionState({ status: "unknown", waitingFor: null }).tone).toBe("unknown");
  });
});

describe("stale claims", () => {
  const q = (ready: string[], onHold: { id: string; reason: string; stale?: boolean }[]) => ({ ready: ready.map((id) => ({ id, hash: "h" })), onHold });
  it("keeps holds only the scan knew about and takes stale marks from the snapshot", () => {
    const scan = q(["i0"], [{ id: "i1", reason: "claimed by branch claude/a-b" }, { id: "i2", reason: "depends on other: x" }]);
    const snap = q(["i0", "i2"], [{ id: "i1", reason: "stale claim: …", stale: true }]);
    const m = mergeQueue(scan, snap);
    expect(m.ready.map((e) => e.id)).toEqual(["i0"]);
    expect(m.onHold.map((h) => [h.id, !!h.stale])).toEqual([["i1", true], ["i2", false]]);
  });
  it("a stale claim is held and not selected by default, and leaves the held list once taken back", () => {
    const p = { ...proj, queue: q(["i0"], [{ id: "i2", reason: "stale claim: …", stale: true }]) } as unknown as Project;
    expect(buildApproval(p, ["i0"], new Set(["i0"])).onHold.map((h) => h.id)).toEqual(["i2"]);
    const taken = buildApproval(p, ["i0", "i2"], new Set(["i0", "i2"]));
    expect(taken.items.map((i) => i.id)).toEqual(["i0", "i2"]);
    expect(taken.onHold).toEqual([]);
  });
});

describe("usage figures apart from money (design 9, decision 6)", () => {
  const fig = { tokens: 1_200_000, minutes: 75, cost: 1.5 };
  const row = (o: object) => ({ item: "x", status: "merged", rawStatus: "merged", pr: null, prState: null, note: "", ...o }) as never;

  it("shows tokens and minutes with cost tracking off, and the dollar amount only with it on", () => {
    expect(fmtUsage(visibleUsage(fig, false))).toBe("1.2M tokens · 1h 15m");
    expect(fmtUsage(visibleUsage(fig, true))).toBe("1.2M tokens · 1h 15m · $1.50");
    expect(fmtUsage(visibleUsage(fig, false))).not.toContain("$");
  });

  it("never lets a dollar amount through while cost tracking is off, whatever the shape of the figure", () => {
    expect(visibleUsage({ cost: 9 }, false)).toEqual({ tokens: null, minutes: null, cost: null });
    expect(fmtUsage(visibleUsage({ cost: 9 }, false))).toBe("");
    expect(visibleUsage({ tokens: 5, cost: undefined }, false)).toEqual({ tokens: 5, minutes: null, cost: null });
    expect(fmtUsage(visibleUsage({}, true))).toBe("");
    // a ledger's totals and a row take the same path
    expect(fmtUsage(visibleUsage(ledgerTotals([row({ tokens: 2000, minutes: 10, cost: 3 })]), false))).toBe("2k tokens · 10m");
  });

  it("tells a ledger with dollar figures from one with tokens or minutes alone", () => {
    const usageOnly = [row({ tokens: 1500 }), row({ minutes: 5 })];
    expect(hasCostFigures(usageOnly)).toBe(false);
    expect(hasCostColumns(usageOnly)).toBe(true);
    expect(hasCostFigures([row({ cost: 0 })])).toBe(true);
    expect(hasCostFigures([row({})])).toBe(false);
  });
});

describe("provenance of typed and read figures", () => {
  it("never labels a typed figure measured", () => {
    expect(typedProvenance("measured")).toBe("reported");
    expect(typedProvenance("estimated")).toBe("estimated");
    expect(typedProvenance("reported")).toBe("reported");
    expect(figureFromInputs("100", "", "", "measured")).toMatchObject({ provenance: "reported" });
    expect(figureFromInputs("100", "", "", "estimated")).toMatchObject({ provenance: "estimated" });
  });
  it("keeps measured for what the usage reader read", () => {
    const u = { messages: 1, sessions: 1, input: 10, output: 5, cacheCreation: 0, cacheRead: 0, filesSkipped: 0 } as Parameters<typeof actualFromUsage>[0];
    expect(actualFromUsage(u, null)?.provenance).toBe("measured");
  });
});

describe("price table for a record", () => {
  const v1 = { version: 1, perMillionTokens: 10, perHour: 60, updated: "2026-01-01T00:00:00Z" } as never;
  const v2 = { version: 2, perMillionTokens: 20, perHour: 60, updated: "2026-02-01T00:00:00Z" } as never;
  it("the saved table wins over the latest", () => { expect(priceForRecord(v1, v2)).toBe(v1); });
  it("falls back to the latest when the record has none", () => {
    expect(priceForRecord(null, v2)).toBe(v2);
    expect(priceForRecord(undefined, v2)).toBe(v2);
    expect(priceForRecord(null, null)).toBeNull();
  });
  it("notes a newer table only when one exists", () => {
    expect(newerPriceNote(v1, v2, false)).toBe("A newer price table (v2) exists; this run keeps v1.");
    expect(newerPriceNote(v2, v2, false)).toBeNull();
    expect(newerPriceNote(v2, v1, false)).toBeNull();
    expect(newerPriceNote(null, v2, false)).toBeNull();
    expect(newerPriceNote(v1, null, false)).toBeNull();
  });
  it("shows no version while amounts are hidden", () => { expect(newerPriceNote(v1, v2, true)).not.toMatch(/\d/); });
});
