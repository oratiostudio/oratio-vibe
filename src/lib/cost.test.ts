import { beforeEach, describe, expect, it } from "vitest";
import { confirmConsent, exportKinds, exposureWarning, forgetCostData, getAlertShare, getBudget, loadConsent, setAlertShare, setBudget, setUsageLogs, usageLogsOn, projectCostOn, setProjectCost } from "./cost";

class Mem {
  m = new Map<string, string>();
  get length() { return this.m.size; }
  key(i: number) { return [...this.m.keys()][i] ?? null; }
  getItem(k: string) { return this.m.get(k) ?? null; }
  setItem(k: string, v: string) { this.m.set(k, v); }
  removeItem(k: string) { this.m.delete(k); }
}
let s: Mem;
beforeEach(() => { s = new Mem(); });

describe("cost opt-in", () => {
  it("is off by default and cannot be turned on before the notice is confirmed", () => {
    expect(projectCostOn(s, "/p")).toBe(false);
    expect(setProjectCost(s, "/p", true)).toBe(false);
    expect(projectCostOn(s, "/p")).toBe(false);
  });
  it("confirming leaves every switch off, then each project opts in on its own", () => {
    const c = confirmConsent(s);
    expect(Object.values(c.allow).every((v) => v === false)).toBe(true);
    expect(setProjectCost(s, "/a", true)).toBe(true);
    expect(projectCostOn(s, "/a")).toBe(true);
    expect(projectCostOn(s, "/b")).toBe(false);
    setProjectCost(s, "/a", false);
    expect(projectCostOn(s, "/a")).toBe(false);
  });
  it("only a literal true counts as a switch on, even in tampered storage", () => {
    s.setItem("pe.cost.consent", JSON.stringify({ confirmedAt: "2026-12-15T00:00:00Z", allow: { handoff: "yes", mcpCli: 1, exports: true } }));
    expect(loadConsent(s)?.allow).toEqual({ handoff: false, mcpCli: false, exports: true, usageLogs: false });
    s.setItem("pe.cost.consent", "not json");
    expect(loadConsent(s)).toBeNull();
  });
});

describe("forget", () => {
  it("deletes every cost key, nothing else, and reports what it deleted", () => {
    s.setItem("pe.theme", "dark");
    confirmConsent(s, { exports: true });
    setProjectCost(s, "/a", true); setProjectCost(s, "/b", true);
    s.setItem("pe.cost.future", "x");
    const f = forgetCostData(s);
    expect(f.keys).toBe(3);
    expect(f.lines.join("|")).toMatch(/confirmed cost notice.*\|cost tracking turned on for 2 projects\|1 other cost record/);
    expect([...s.m.keys()]).toEqual(["pe.theme"]);
    expect(projectCostOn(s, "/a")).toBe(false);
    expect(forgetCostData(s)).toEqual({ lines: [], keys: 0 });
  });
});

describe("exposure warning", () => {
  it("warns for public or unknown remotes only when the ledger holds cost columns", () => {
    expect(exposureWarning(true, "public")).toMatch(/public/);
    expect(exposureWarning(true, "unknown")).toMatch(/cannot confirm/);
    expect(exposureWarning(true, null)).toMatch(/cannot confirm/);
    expect(exposureWarning(true, "private")).toBeNull();
    expect(exposureWarning(true, "none")).toBeNull();
    expect(exposureWarning(false, "public")).toBeNull();
    expect(exposureWarning(false, "public", false)).toBeNull();
    expect(exposureWarning(false, "unknown", false)).toBeNull();
    // Tokens or minutes alone: a softer note about usage, not money.
    expect(exposureWarning(false, "public", true)).toMatch(/usage figures/);
    expect(exposureWarning(false, "public", true)).not.toMatch(/cost figures/);
    expect(exposureWarning(false, "unknown", true)).toMatch(/cannot confirm/);
    expect(exposureWarning(false, "private", true)).toBeNull();
    expect(exposureWarning(true, "public", true)).toMatch(/cost figures/);
  });
});

describe("budget", () => {
  it("is per project, ignores junk, clears on null, and is deleted by forget", () => {
    expect(getBudget(s, "/a")).toBeNull();
    expect(setBudget(s, "/a", 250)).toBe(true);
    expect(getBudget(s, "/a")).toBe(250);
    expect(getBudget(s, "/b")).toBeNull();
    expect(setBudget(s, "/a", -5)).toBe(false);
    expect(setBudget(s, "/a", NaN)).toBe(false);
    expect(getBudget(s, "/a")).toBe(250);
    expect(forgetCostData(s).keys).toBe(1);
    expect(getBudget(s, "/a")).toBeNull();
    setBudget(s, "/a", 5); setBudget(s, "/a", null);
    expect(getBudget(s, "/a")).toBeNull();
  });
});

describe("usage-log opt-in", () => {
  it("an opt-in given before the reader covered git worktree folders no longer counts", () => {
    s.setItem("pe.cost.usagelogs", JSON.stringify(["/a"]));
    expect(usageLogsOn(s, "/a")).toBe(false);
    // nor does one given before it read the names of models
    s.setItem("pe.cost.usagelogs.v2", JSON.stringify(["/a"]));
    expect(usageLogsOn(s, "/a")).toBe(false);
    expect(setUsageLogs(s, "/a", true)).toBe(true);
    expect(usageLogsOn(s, "/a")).toBe(true);
  });
  it("works with cost tracking off and no notice, and invents no notice", () => {
    expect(projectCostOn(s, "/a")).toBe(false);
    expect(setUsageLogs(s, "/a", true)).toBe(true);
    expect(usageLogsOn(s, "/a")).toBe(true);
    expect(usageLogsOn(s, "/b")).toBe(false);
    expect(loadConsent(s)).toBeNull();
    expect(projectCostOn(s, "/a")).toBe(false);
    expect(setUsageLogs(s, "/a", false)).toBe(true);
    expect(usageLogsOn(s, "/a")).toBe(false);
    expect(s.length).toBe(0);
  });
  it("with cost tracking off, forget removes the opt-in and counts it", () => {
    setUsageLogs(s, "/a", true);
    const f = forgetCostData(s);
    expect(f.lines.join("|")).toMatch(/permission to read usage logs for 1 project/);
    expect(usageLogsOn(s, "/a")).toBe(false);
    expect(s.length).toBe(0);
  });
  it("is per project, records the notice switch when a notice exists, and survives cost tracking being turned off", () => {
    confirmConsent(s);
    expect(setUsageLogs(s, "/a", true)).toBe(true);
    setUsageLogs(s, "/a", false);
    setProjectCost(s, "/a", true);
    expect(usageLogsOn(s, "/a")).toBe(false);
    expect(setUsageLogs(s, "/a", true)).toBe(true);
    expect(usageLogsOn(s, "/a")).toBe(true);
    expect(usageLogsOn(s, "/b")).toBe(false);
    expect(loadConsent(s)?.allow.usageLogs).toBe(true);
    setProjectCost(s, "/a", false);
    expect(usageLogsOn(s, "/a")).toBe(true);
  });
  it("is reported and removed by forget", () => {
    confirmConsent(s); setProjectCost(s, "/a", true); setUsageLogs(s, "/a", true);
    const f = forgetCostData(s);
    expect(f.lines.join("|")).toMatch(/permission to read usage logs for 1 project/);
    expect(usageLogsOn(s, "/a")).toBe(false);
    expect(s.length).toBe(0);
  });
});

describe("alert threshold", () => {
  it("defaults to 80, accepts 1 to 100 only, and is deleted by forget", () => {
    expect(getAlertShare(s)).toBe(80);
    expect(setAlertShare(s, 60)).toBe(true);
    expect(getAlertShare(s)).toBe(60);
    for (const bad of [0, 101, 1.5, NaN]) expect(setAlertShare(s, bad)).toBe(false);
    expect(getAlertShare(s)).toBe(60);
    expect(forgetCostData(s).keys).toBe(1);
    expect(getAlertShare(s)).toBe(80);
  });
});

describe("exportKinds", () => {
  it("offers the usage report always and the full report only with cost tracking on and the exports switch on", () => {
    expect(exportKinds(false, false)).toEqual({ usage: true, full: false });
    expect(exportKinds(false, true)).toEqual({ usage: true, full: false });
    expect(exportKinds(true, false)).toEqual({ usage: true, full: false });
    expect(exportKinds(true, true)).toEqual({ usage: true, full: true });
  });
});
