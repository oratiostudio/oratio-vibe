import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { PanelBody, type Panel } from "../components/StepPanel";
import { STEPS, type Piece, type Place, type Sign } from "./graph";
import { placeText, reported, runnerFacts, sessionFacts, sessionModelText, tiedBy, workersOf, type Reports } from "./step";
import type { Project } from "./types";

const p = {
  path: "/r/vault", name: "vault", git: true, gh: "ok", defaultBranch: "main", prs: [], branches: [], leadPrompt: "prompts/llama.md", queue: { ready: [], onHold: [] },
  items: [{ id: "i0", text: "Q1 — Feed the llama", rowId: "Q1", state: "todo", section: "", file: "ROADMAP.md" }],
} as unknown as Project;
const job = (state: string, place: Place | null) => ({ from: "job", id: 4, state, pr: 7, place, by: "number" }) as Sign;
const session = { from: "session", branch: "claude/llama", pid: 5, name: "feed the llama", status: "waiting", waitingFor: "llama approval", place: "build", by: "branch" } as Sign;
const piece = (place: Place | null, signs: Sign[], itemId: string | null = "i0"): Piece => ({ key: "k", itemId, place, signs });
const limits = { attempts: 2, furtherTurns: 4, tokens: 2_000_000, turns: 100, minutes: 60 };
const live = (feed: object | null, kept: object = {}): Reports => ({ type: "live", jobs: [{ job: { id: 4 }, createdAt: 0, feed, ...kept }], running: 1, truncated: false, stopped: false, repositories: [], paused: [], limits }) as unknown as Reports;
const tokens = { input: 1200, output: 30, cacheCreation: 4, cacheRead: 9 };
const text = (h: string) => [...h.matchAll(/>([^<]+)/g)].map((m) => m[1]).join(" ");
const show = (panel: Panel, pieces: Piece[], masked = false, l: Reports = undefined, project = p) =>
  text(renderToStaticMarkup(createElement(PanelBody, { panel, p: project, graph: { pieces, held: 0, oldBranches: 0 }, live: l, masked, onOpen: () => {} })));

describe("the panel of a step", () => {
  it("says loop, tool and model for the runner and for a session, at every step", () => {
    for (const s of STEPS) {
      const t = show({ t: "step", id: s.id }, [piece(s.id, [])]);
      expect(t).toContain("1 here now");
      for (const w of ["Loop", "Tool", "Model"]) expect(t.split(w)).toHaveLength(3);
      for (const f of [runnerFacts(s.id, false), sessionFacts(s.id, true)]) for (const v of Object.values(f)) expect(t).toContain(v.replace(/'/g, "&#x27;"));
    }
  });
  it("does not claim a tool for the runner, or a model for a session", () => {
    for (const at of ["build", "checks", "review"] as const) {
      expect(runnerFacts(at, false).tool).toContain("The panel of a job says");
      expect(sessionFacts(at, true)).toMatchObject({ tool: "Claude Code", model: expect.stringContaining("once you allow") });
    }
  });
  it("names no dollar amount, and hides the token limit with the amounts", () => {
    expect(runnerFacts("build", false).loop).toContain("2,000,000");
    expect(runnerFacts("build", true).loop).not.toContain("2,000,000");
    for (const s of STEPS) expect(runnerFacts(s.id, false).loop).not.toMatch(/\$|dollar/);
  });
  it("links the lead prompt only when there is one", () => {
    const at: Panel = { t: "step", id: "build" };
    expect(show(at, [])).toContain("Open the dev-lead prompt");
    const none = show(at, [], false, undefined, { ...p, leadPrompt: null });
    expect(none).not.toContain("Open the dev-lead prompt");
    expect(none).toContain("this project has no dev-lead prompt");
  });
});

describe("the panel of a piece", () => {
  const at: Panel = { t: "piece", key: "k" };
  it("gives the model its agent reported, or says why it is not known", () => {
    expect(reported(live({ model: "claude-x", tokens }), 4, false)).toMatchObject({ model: "claude-x", tokens: expect.stringContaining("1,234 tokens") });
    expect(reported(live({ model: "claude-x", tokens }), 4, true).tokens).toBe("Tokens ••••");
    expect(reported(live({ model: null, tokens }), 4, false).model).toMatch(/^Not known/);
    for (const l of [live(null), null, { type: "refused", reason: "off" } as Reports]) expect(reported(l, 4, false).model).toMatch(/^Not known/);
    expect(reported(live({ model: "claude-x", tokens }), 5, false).model).toBe("Not known: this job is not in the runner's answer.");
    expect(reported(undefined, 4, false).model).toBe("Asking the runner…");
  });
  it("shows a job and a session on the same piece apart", () => {
    const w = workersOf(piece("checks", [job("checks running", "checks"), session]), p, live({ model: "claude-x", tokens }), false, false);
    expect(w.map((x) => x.title)).toEqual(["Runner job 4: checks running", "Session feed the llama: waits for you: llama approval"]);
    expect(w[0].facts).toMatchObject({ model: "claude-x", tool: expect.stringMatching(/^Not known/) });
    expect(w[1].facts.tool).toBe("Claude Code");
  });
  it("keeps what the agent of a merged job reported", () => {
    const [w] = workersOf(piece("merge", [job("merged", "merge")]), p, live({ model: "claude-x", tokens }), false, false);
    expect(w.facts).toMatchObject({ model: "claude-x", tool: expect.stringMatching(/^Not known/), loop: expect.stringMatching(/^Nothing repeats/) });
  });
  it("gives a session's model only from a usage log that may be read", () => {
    expect(sessionModelText("off", 5)).toContain("allow it under Cost");
    expect(sessionModelText({}, 5)).toContain("Asking");
    expect(sessionModelText({ 5: null }, 5)).toMatch(/^Not known/);
    const [w] = workersOf(piece("build", [session]), p, null, false, false, { 5: "claude-x" });
    expect(w.facts.model).toBe("claude-x");
  });
  it("says that jobs start only while the owner runs the runner", () => {
    expect(runnerFacts("approve", false).loop).toContain("until project-runner run takes it up");
    for (const id of ["build", "checks", "review", "merge"] as const) expect(show({ t: "step", id }, [])).toContain("only while project-runner run runs");
  });
  it("promises no second attempt to a job on a further turn", () => {
    const loop = (pr: number | null) => workersOf(piece("build", [{ ...job("building", "build"), pr } as Sign]), p, live(null), false, false)[0].facts.loop;
    expect(loop(7)).toContain("If it fails, the job needs your decision.");
    expect(loop(7)).not.toContain("second one");
    expect(loop(null)).toContain("a second one if the first fails");
  });
  const used = { attempts: 1, furtherTurns: 0, tokens: 12_000, turns: 9, seconds: 330 };
  it("gives the tool and the model the runner kept, and what the job used of its limits", () => {
    const facts = (kept: object, hidden = false) => workersOf(piece("build", [{ ...job("building", "build"), pr: null } as Sign]), p, live({ model: "old", tokens }, kept), false, hidden)[0].facts;
    const f = facts({ tool: "claude-code", model: "claude-x", used });
    expect(f).toMatchObject({ tool: "Claude Code", model: "claude-x" });
    expect(f.loop).toContain("Attempt 1 of 2. Used so far: 12,000 of 2,000,000 tokens, 9 of 100 turns, 5 of 60 minutes.");
    // its own limits stand there, not the usual ones
    expect(f.loop).not.toContain("Unless runner.json");
    expect(facts({ used }, true).loop).toContain("•••• tokens");
    expect(facts({ used }, true).loop).not.toContain("12,000");
    expect(facts({ used: { ...used, attempts: 2, furtherTurns: 1 } }).loop).toContain("Attempt 2 of 2. Further turns: 1 of 4.");
    expect(facts({ used: { ...used, attempts: 3 } }).loop).toContain("Attempt 3: you queued it again after the 2 it gets by itself.");
    // a runner from before
    expect(facts({})).toMatchObject({ tool: expect.stringMatching(/^Not known/), model: "old", loop: expect.stringContaining("Unless runner.json") });
    expect(facts({ tool: "another" }).tool).toBe("another");
  });
  it("says at which step a stopped job stopped, and that nothing repeats there", () => {
    const stopped = (state: string, place: Place, at: string, pr: number | null = null) => ({ ...job(state, place), pr, stoppedAt: at }) as Sign;
    const [w] = workersOf(piece("build", [stopped("needs decision", "build", "building")]), p, live(null, { used }), false, false);
    expect(w.title).toBe("Runner job 4: needs your decision, stopped at Build");
    expect(w.facts.loop).toBe("Stopped at Build. It goes on only when you queue it again. Attempt 1 of 2. Used so far: 12,000 of 2,000,000 tokens, 9 of 100 turns, 5 of 60 minutes.");
    // it can go on in other ways, and a merged job cannot be queued again
    const says = (s: Sign) => workersOf(piece("build", [s]), p, live(null, { used }), false, false)[0].facts.loop;
    expect(says(stopped("failed", "build", "building"))).toContain("tries it again while it has an attempt left");
    expect(says(stopped("needs decision", "checks", "checks pending", 7))).toContain("when its pull request is merged");
    expect(says(stopped("needs decision", "merge", "merged", 7))).toContain("Stopped at Merge. It is done when the default branch and the required checks of its pull request are green. Attempt");
    // set aside before anything ran
    const [q] = workersOf(piece("approve", [stopped("parked", "approve", "queued")]), p, live(null, { used: { ...used, attempts: 0 } }), false, false);
    expect(q.facts).toEqual({ loop: "Stopped at Approve. It goes on only when you queue it again. No attempt yet.", tool: "None: no agent has run for this job.", model: "None: no agent has run for this job." });
  });
  it("keeps the first attempt of a job that is queued again", () => {
    const [w] = workersOf(piece("approve", [job("queued", "approve")]), p, live(null, { tool: "claude", model: "claude-x", used }), false, false);
    expect(w.facts).toMatchObject({ model: "claude-x", loop: expect.stringMatching(/until project-runner run takes it up.*Attempt 1 of 2/) });
  });
  it("does not guess at which step a stopped job is", () => {
    const [w] = workersOf(piece(null, [job("needs decision", null)]), p, live(null), false, false);
    expect(w.facts.loop).toBe("Stopped. The runner does not say at which step.");
    expect(placeText(null)).toBe("Step not known");
  });
  it("gives a queued job no agent, and says not known when nobody is on a piece", () => {
    expect(workersOf(piece("approve", [job("queued", "approve")]), p, live(null), false, false)[0]).toMatchObject({ tokens: null, facts: { model: expect.stringMatching(/^None/) } });
    expect(show(at, [piece("review", [])])).toContain("no runner job is tied to it");
    expect(show(at, [piece("review", [])]).match(/Not known/g)).toHaveLength(3);
  });
  it("says how the work is tied to its item, each way once", () => {
    expect(tiedBy(piece("build", [session, session]))).toEqual(["The branch's name holds the item's id."]);
    expect(tiedBy(piece("build", [session], null))[0]).toContain("could not be tied");
  });
  it("shows no private word when masked", () => {
    const all = [piece("build", [session, job("building", "build")])];
    expect(show(at, all)).toContain("llama");
    const t = show(at, all, true);
    expect(t).not.toMatch(/llama/i);
    expect(t).toContain("Q1");
    expect(show({ t: "step", id: "build" }, all, true)).not.toMatch(/llama/i);
  });
  it("says so when the work left the graph while the panel was open", () => {
    expect(show(at, [])).toContain("not on the graph any more");
  });
});
