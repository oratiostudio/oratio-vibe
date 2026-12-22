import { describe, expect, it } from "vitest";
import { applyHolds, fmtAge, rollup } from "./programme";
import type { Ledger, Project } from "./types";

const proj = (name: string, o: object = {}) => ({ name, path: `/${name}`, items: [], queue: { ready: [], onHold: [] }, ...o }) as unknown as Project;
const row = (item: string, status: string, o: object = {}) => ({ item, status, rawStatus: status, pr: null, prState: null, note: "", ...o });
const ledger = (rows: object[], modified = 0) => ({ path: "L.md", status: "running", rows, before: null, after: null, parsed: true, modified }) as unknown as Ledger;
const NOW = 1_000_000;

describe("programme roll-up", () => {
  const prog = { name: "P", projects: ["/a", "/b", "/gone"], budgetUsd: 100 };
  const projects = { "/a": proj("a", { items: [{ text: "Stuck thing", state: "blocked", kind: "checkbox" }, { text: "TODO in code", state: "blocked", kind: "codeTodo" }] }), "/b": proj("b") };
  const ledgers = {
    "/a": [ledger([row("Pick provider", "needsDecision"), row("Old", "parked"), row("Fine", "merged", { cost: 5 })], NOW - 3 * 86400)],
    "/b": [ledger([row("Pick db", "needsDecision", {}), row("Wait", "blocked"), row("X", "merged", { cost: 7 })], NOW - 86400)],
  };

  it("counts stuck items and decisions, orders the log decisions first then oldest first, and lists missing projects", () => {
    const r = rollup(prog, projects, ledgers, {}, () => false, false, NOW);
    expect(r.found).toBe(2);
    expect(r.missing).toEqual(["/gone"]);
    expect(r.decisions).toBe(2);
    expect(r.stuck).toBe(3); // parked, blocked ledger row, roadmap blocked (code TODOs are not counted)
    expect(r.oldestDecisionSecs).toBe(3 * 86400);
    expect(r.log.map((e) => `${e.kind}:${e.text}`)).toEqual(["decision:Pick provider", "decision:Pick db", "blocked:Wait", "blocked:Stuck thing", "parked:Old"]);
  });

  it("shows no amounts unless allowed, and sums spend only over projects with cost tracking on", () => {
    expect(rollup(prog, projects, ledgers, {}, () => true, false, NOW)).toMatchObject({ spend: null, budget: null, remaining: null });
    expect(rollup(prog, projects, ledgers, {}, () => false, true, NOW)).toMatchObject({ spend: null, budget: null, costProjects: 0 });
    const r = rollup(prog, projects, ledgers, {}, (p) => p === "/a", true, NOW);
    expect(r).toMatchObject({ costProjects: 1, spend: 5, budget: 100, remaining: 95 });
    expect(rollup(prog, projects, ledgers, {}, () => true, true, NOW)).toMatchObject({ spend: 12, remaining: 88 });
  });

  it("falls back to a run's actual cost and says nothing when no spend is known", () => {
    const none = { "/a": [ledger([row("x", "queued")])], "/b": [] };
    expect(rollup(prog, projects, none, {}, () => true, true, NOW)).toMatchObject({ spend: null, remaining: null });
    const runs = { "/a": { actual: { cost: 9, tokens: null, minutes: null, provenance: "reported" } } } as never;
    expect(rollup(prog, projects, none, runs, () => true, true, NOW)).toMatchObject({ spend: 9, remaining: 91 });
  });
});

describe("programme roll-up with the lead runner", () => {
  const prog = { name: "P", projects: ["/a", "/a2"], budgetUsd: 100 };
  const projects = { "/a": proj("a"), "/a2": proj("a2") };
  const jobs = ledger([row("i1", "needsDecision", { tokens: 1_000_000, minutes: 1 }), row("i2", "merged", { pr: 9, tokens: 500_000 })]);
  const price = { version: 1, perMillionTokens: 10, perHour: 0, updated: "d" } as never;
  const session = { "/a": [ledger([row("done", "merged", { pr: 9, cost: 3, tokens: 1 })])] };

  it("adds runner spend and decisions once per repository, and prices nothing with cost tracking off", () => {
    const r = rollup(prog, projects, session, {}, () => true, true, NOW, { "/a": jobs, "/a2": jobs }, price);
    expect(r).toMatchObject({ spend: 13, remaining: 87, decisions: 1 });
    expect(r.log).toMatchObject([{ project: "a", text: "i1", source: "runner" }]);
    expect(rollup(prog, projects, session, {}, () => false, true, NOW, { "/a": jobs }, price)).toMatchObject({ spend: null, decisions: 1 });
    expect(rollup(prog, projects, session, {}, () => true, true, NOW, { "/a": jobs })).toMatchObject({ spend: 3 });
  });

  it("keeps runner spend when only the second checkout tracks cost, and matches pull requests across checkouts", () => {
    const both = { "/a": jobs, "/a2": jobs };
    // cost tracking on for /a2 only: $10 for i1, $5 for i2
    expect(rollup(prog, projects, {}, {}, (p) => p === "/a2", true, NOW, both, price)).toMatchObject({ spend: 15 });
    // the second checkout's ledger lists pull request 9 with its own $3
    expect(rollup(prog, projects, { "/a2": session["/a"] }, {}, () => true, true, NOW, both, price)).toMatchObject({ spend: 13 });
  });
});

describe("cross-project holds", () => {
  const p = proj("app", { queue: { ready: [{ id: "i0", hash: "h" }, { id: "i1", hash: "h" }], onHold: [{ id: "i2", reason: "marked blocked" }] } });
  it("moves held ids from ready to on hold and never un-holds", () => {
    const q = applyHolds(p, [{ id: "i0", reason: "depends on api: x" }, { id: "i2", reason: "other" }]).queue;
    expect(q.ready.map((e) => e.id)).toEqual(["i1"]);
    expect(q.onHold.map((h) => h.id)).toEqual(["i2", "i0"]);
    expect(q.onHold[0].reason).toBe("marked blocked");
    expect(applyHolds(p, [])).toBe(p);
  });
  it("formats ages", () => {
    expect([fmtAge(null), fmtAge(100), fmtAge(7200), fmtAge(3 * 86400)]).toEqual(["age unknown", "under 1h", "2h", "3d"]);
  });
});
