import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { RangeFields } from "../components/LandedRecord";
import { reportedText, StatusReport } from "../components/StatusReport";
import type { Project } from "./types";

describe("status report", () => {
  it("says how many projects are in it and whose texts are left out", () => {
    expect(reportedText({ path: "", projects: 1, withheld: 0 })).toBe("1 project in the report.");
    expect(reportedText({ path: "", projects: 1, withheld: 1 })).toBe("1 project in the report. Texts were left out for it.");
    expect(reportedText({ path: "", projects: 3, withheld: 1 })).toBe("3 projects in the report. Texts were left out for 1 project.");
    expect(reportedText({ path: "", projects: 3, withheld: 3 })).toContain("for all of them");
  });
  it("is closed at first and names no project", () => {
    const html = renderToStaticMarkup(createElement(StatusReport, { projects: [{ name: "llama" } as Project], useGh: false, masked: true }));
    expect(html).toContain("Export status report…");
    expect(html).not.toContain("llama");
  });
  it("offers the same range as the audit record", () => {
    const html = renderToStaticMarkup(createElement(RangeFields, { days: { from: "2026-01-01", to: "2026-01-31" }, onPick: () => {} }));
    for (const t of ["Last 30 days", "This quarter", "Everything", "2026-01-01", "Both days are included"]) expect(html).toContain(t);
  });
});
