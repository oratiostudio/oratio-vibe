import { describe, expect, it } from "vitest";
import { shouldRescan, RESCAN_INTERVAL_MS as I } from "./rescan";

describe("shouldRescan", () => {
  it("skips when the last scan was too recent", () => {
    expect(shouldRescan(1000, 1000 + I - 1, false, false)).toBe(false);
  });
  it("scans once the interval has passed", () => {
    expect(shouldRescan(1000, 1000 + I, false, false)).toBe(true);
    expect(shouldRescan(0, 1_000_000, false, false)).toBe(true);
  });
  it("never scans while a scan is running", () => {
    expect(shouldRescan(0, 10 * I, true, false)).toBe(false);
  });
  it("never scans while the window is hidden", () => {
    expect(shouldRescan(0, 10 * I, false, true)).toBe(false);
  });
});
