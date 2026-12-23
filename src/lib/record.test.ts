import { describe, expect, it } from "vitest";
import { auditRange } from "./record";

const local = (y: number, m: number, d: number) => new Date(y, m - 1, d).getTime() / 1000;

describe("auditRange", () => {
  it("includes both days in local time, across a month end", () => {
    expect(auditRange("2026-03-01", "2026-03-31", "Europe/Lisbon")).toEqual({
      fromDay: "2026-03-01", toDay: "2026-03-31", timeZone: "Europe/Lisbon", fromSecs: local(2026, 3, 1), toSecs: local(2026, 4, 1),
    });
  });
  it("leaves an open side open", () => {
    expect(auditRange(null, null, "UTC")).toEqual({ fromDay: null, toDay: null, timeZone: "UTC", fromSecs: null, toSecs: null });
  });
});
