import { describe, expect, it } from "vitest";
import { MASK, usageText, usdText } from "./amounts";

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
