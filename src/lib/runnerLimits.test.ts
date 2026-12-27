import { describe, expect, it } from "vitest";
import { draftOf, parseLimits } from "./runnerLimits";

const defaults = { tokens: 2_000_000, usd: 10, turns: 100, minutes: 60 };

describe("parseLimits", () => {
  it("reads back what it was given", () => {
    expect(parseLimits(draftOf(defaults))).toEqual({ limits: defaults });
    expect(parseLimits({ ...draftOf(defaults), usd: " 0.5 " })).toEqual({ limits: { ...defaults, usd: 0.5 } });
  });

  it("refuses what the runner would refuse", () => {
    for (const [key, text] of [["tokens", "0"], ["tokens", ""], ["turns", "1.5"], ["usd", "0.001"], ["usd", "x"], ["minutes", "10081"]] as const) {
      expect(parseLimits({ ...draftOf(defaults), [key]: text })).toHaveProperty("error");
    }
  });
});
