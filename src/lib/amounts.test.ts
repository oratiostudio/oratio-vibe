import { describe, expect, it } from "vitest";
import { MASK, priceUsedText, pricesText, usageReadText, usageText, usdText } from "./amounts";

describe("hide amounts", () => {
  it("shows figures normally and masks every one when hidden", () => {
    expect(usdText(12.5, false)).toBe("$12.50");
    expect(usdText(12.5, true)).toBe(MASK);
    const u = { tokens: 1500, minutes: 30, cost: 2 };
    expect(usageText(u, false)).toBe("1.5k tokens · 30m · $2.00");
    expect(usageText(u, true)).toBe(MASK);
    expect(usageText(u, true)).not.toMatch(/\d/);
  });
  it("shows nothing, not a mask, when there is nothing to hide", () => {
    expect(usageText({}, true)).toBe("");
  });
});

describe("hide amounts: usage-read message and price line", () => {
  const u = { messages: 42, sessions: 3, cacheRead: 987654, filesSkipped: 2 };
  it("prints counts when shown and none when hidden", () => {
    expect(usageReadText(u, 12345, false)).toContain("12,345 tokens");
    const hidden = usageReadText(u, 12345, true);
    expect(hidden).toMatch(/^Usage read\./);
    expect(hidden).not.toMatch(/\d/);
    expect(usageReadText({ ...u, filesSkipped: 0 }, 1, true)).toBe("Usage read.");
    const split = { ...u, input: 111, output: 222, cacheCreation: 333 };
    expect(usageReadText(split, 666, false)).toContain("input 111, output 222, cache creation 333");
    expect(usageReadText(split, 666, true)).toBe("Usage read. Some files were skipped (too large or too many).");
  });
  it("masks the price table line and the prices", () => {
    const t = { version: 3, updated: "2026-12-01T00:00:00Z", perMillionTokens: 15, perHour: 40 };
    expect(priceUsedText(t, false)).toContain("v3");
    expect(priceUsedText(t, true)).not.toMatch(/\d/);
    expect(priceUsedText(null, true)).toBeNull();
    expect(pricesText(t, false)).toContain("$15 per million tokens");
    expect(pricesText(t, true)).toBe(MASK);
    expect(pricesText(null, true)).toBe("not set");
  });
});
