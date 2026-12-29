import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { OperateBody } from "../components/OperateView";
import type { OperateLine, OperatePage } from "./operate";
import { GROUPS } from "./projectTabs";

// Every note here says "llama", so one match is one leak.
const line = (id: string, group: OperateLine["group"], more: Partial<OperateLine> = {}): OperateLine =>
  ({ id, group, text: `Line ${id}.`, item: `Item ${id}`, done: null, earlier: null, ...more });
const page = (more: Partial<OperatePage> = {}): OperatePage => ({
  on: true, unsure: false,
  lines: [
    line("MON1", "monitoring", { done: { seq: 2, at: "2026-12-28T12:00:00Z", note: "llama pings" } }),
    line("BAK1", "backup", { earlier: 3 }),
    line("INC1", "incident"),
  ],
  ...more,
});
const html = (p: OperatePage, more: { masked?: boolean; onAdd?: (items: string[]) => void } = {}) =>
  renderToStaticMarkup(createElement(OperateBody, { page: p, name: "p", masked: false, busy: false, onSwitch: () => {}, onMark: async () => true, onTakeBack: () => {}, ...more }));

describe("the Operate page", () => {
  it("is a view of Plan", () => {
    expect(GROUPS.find((g) => g.id === "plan")!.views).toContain("operate");
  });
  it("shows only the switch while off", () => {
    const out = html(page({ on: false, lines: [] }));
    expect(out).toContain("Runs a service");
    expect(out).toContain("The checklist is off for this project.");
    expect(out).not.toContain("Monitoring");
  });
  it("shows the three groups, what is done and what is not", () => {
    const out = html(page());
    expect(out).toMatch(/Monitoring.*✓ Line MON1\..*marked by you.*llama pings.*Backup.*○ Line BAK1\..*Not done.*earlier wording.*Incident.*○ Line INC1\..*Not done/);
    expect(out).toContain('aria-label="Take back the mark of MON1"');
    expect(out).toContain('aria-label="Mark INC1 done"');
    // a mark for an earlier wording can be taken back without marking the new one
    expect(out).toContain('aria-label="Take back the mark of BAK1"');
    expect(out).not.toContain('aria-label="Take back the mark of INC1"');
  });
  it("offers an item only for a missing line: added with Edit items, else to copy", () => {
    const off = html(page());
    expect(off).toContain('aria-label="Copy the item for INC1"');
    expect(off).toContain("Item INC1</pre>");
    expect(off).not.toMatch(/Make an item|item for MON1|Item MON1/);
    const on = html(page(), { onAdd: () => {} });
    expect(on).toContain('aria-label="Make an item for BAK1"');
    expect(on).not.toMatch(/Copy the item|item for MON1/);
  });
  it("hides notes under Hide private and offers nothing to press", () => {
    const out = html(page(), { masked: true });
    expect(out).not.toMatch(/llama|<input|<button/);
    expect(out).toContain("Line MON1.");
  });
});
