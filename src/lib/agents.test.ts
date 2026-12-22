import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AgentTables } from "../components/AgentTables";
import { CONFIDENCE, latestReads, leadTime, rollUp, sourceNote } from "./agents";
import type { AgentSummary, RepoActivity } from "./types";

const summary = (over: Partial<AgentSummary>): AgentSummary => ({
  agent: "claude", role: "authored", confidence: "medium", pullsOpened: 1, pullsOpen: 0, pullsMerged: 1, pullsAbandoned: 0,
  pullsInvolved: 0, commits: 2, branches: 0, leadTimeSecs: 7200, itemsDelivered: 1, ...over,
});
const activity = (over: Partial<RepoActivity> = {}): RepoActivity => ({
  github: "ok", agents: [summary({})], unknown: { pulls: 1, commits: 2, branches: 3 }, conflicts: 0, limited: false,
  pulls: [{ number: 7, title: "secret title", branch: "claude/secret-slug", url: "", state: "merged", commits: 1, commitsRead: true, mergedAt: 1, leadTimeSecs: 1, conflict: false, agents: [{ agent: "claude", role: "authored", confidence: "medium" }] }],
  ...over,
});

describe("rollUp", () => {
  it("sums an agent over repositories and keeps authorship above stronger involvement", () => {
    const [row] = rollUp([
      { project: "a", activity: activity({ agents: [summary({ role: "involved", confidence: "high" })] }) },
      { project: "b", activity: activity({ agents: [summary({ confidence: "low" })] }) },
    ]);
    expect(row).toMatchObject({ role: "authored", confidence: "low", commits: 4, pullsMerged: 2, repositories: ["a", "b"] });
  });
});

describe("words", () => {
  it("names each confidence level and lead time", () => {
    expect(Object.values(CONFIDENCE).map((c) => c.word)).toEqual(["High confidence", "Medium confidence", "Low confidence"]);
    expect([leadTime(null), leadTime(600), leadTime(7200), leadTime(3 * 86400)]).toEqual(["—", "10 min", "2 h", "3 d"]);
  });
  it("says when the numbers are short", () => {
    expect(sourceNote(activity())).toBeNull();
    expect(sourceNote(activity({ github: "error: HTTP 404" }))).toContain("local commits");
    expect(sourceNote(activity({ limited: true }))).toContain("most recent");
  });
});

describe("AgentTables", () => {
  const html = (isPrivate: boolean, hidePrivate: boolean) =>
    renderToStaticMarkup(createElement(AgentTables, { hidePrivate, repos: [{ path: "/a", project: "alpha", private: isPrivate, activity: activity() }] }));

  it("shows agent, repository and confidence in words", () => {
    const out = html(false, true);
    for (const s of ["Claude", "alpha", "Medium confidence", "secret title", "claude/secret-slug", "Unknown (no sign of an AI agent)"]) expect(out).toContain(s);
  });
  it("masks titles and branch names of a private repository under Hide private", () => {
    const out = html(true, true);
    expect(out).not.toMatch(/secret/);
    expect(out).toContain("PR #7 — Private item");
    expect(html(true, false)).toContain("secret title");
  });
});

describe("latestReads", () => {
  const setup = () => {
    const ran: string[] = [];
    const finish: Record<string, () => void> = {};
    const jobs = (...keys: string[]) => keys.map((key) => ({ key, run: () => new Promise<void>((done) => { ran.push(key); finish[key] = done; }) }));
    return { ran, finish, jobs, want: latestReads() };
  };
  const tick = () => new Promise((r) => setTimeout(r));

  it("reads one at a time and does not start a read twice", async () => {
    const { ran, finish, jobs, want } = setup();
    want(jobs("a", "b"));
    want(jobs("a", "b", "c"));
    expect(ran).toEqual(["a"]);
    finish.a();
    await tick();
    finish.b();
    await tick();
    finish.c();
    await tick();
    want(jobs("a", "b", "c"));
    expect(ran).toEqual(["a", "b", "c"]);
  });

  it("drops what is no longer wanted and does not wait for it", async () => {
    const { ran, finish, jobs, want } = setup();
    want(jobs("a", "b"));
    want(jobs("x", "y"));
    expect(ran).toEqual(["a", "x"]);
    finish.a();
    await tick();
    expect(ran).toEqual(["a", "x"]);
    finish.x();
    await tick();
    expect(ran).toEqual(["a", "x", "y"]);
  });
});
