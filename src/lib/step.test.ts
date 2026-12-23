import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { PanelBody, type Panel } from "../components/StepPanel";
import { STEPS, type Piece, type Place, type Sign } from "./graph";
import { placeText, reported, runnerFacts, sessionFacts, tiedBy, workersOf, type Reports } from "./step";
import type { Project } from "./types";

const p = {
  path: "/r/vault", name: "vault", git: true, gh: "ok", defaultBranch: "main", prs: [], branches: [], leadPrompt: "prompts/llama.md",
  items: [{ id: "i0", text: "Q1 — Feed the llama", rowId: "Q1", state: "todo", section: "", file: "ROADMAP.md" }],
} as unknown as Project;
const job = (state: string, place: Place | null) => ({ from: "job", id: 4, state, pr: 7, place, by: "number" }) as Sign;
const session = { from: "session", branch: "claude/llama", pid: 5, name: "feed the llama", status: "waiting", waitingFor: "llama approval", place: "build", by: "branch" } as Sign;
const piece = (place: Place | null, signs: Sign[], itemId: string | null = "i0"): Piece => ({ key: "k", itemId, place, signs });
const live = (feed: object | null): Reports => ({ type: "live", jobs: [{ job: { id: 4 }, createdAt: 0, feed }], running: 1, truncated: false, stopped: false, repositories: [], paused: [] }) as unknown as Reports;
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
      expect(runnerFacts(at, false).tool).toMatch(/^Not known/);
      expect(sessionFacts(at, true)).toMatchObject({ tool: "Claude Code", model: expect.stringMatching(/^Not known/) });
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
    expect(reported(live({ model: "claude-x", tokens }), 4, false)).toEqual({ model: "claude-x", tokens: expect.stringContaining("1,234 tokens") });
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
  it("does not say that the runner works through its jobs today", () => {
    expect(runnerFacts("approve", false).loop).toContain("nothing starts jobs yet");
    for (const id of ["build", "checks", "review", "merge"] as const) expect(show({ t: "step", id }, [])).toContain("Nothing starts its jobs yet");
  });
  it("promises no second attempt to a job on a further turn", () => {
    const loop = (pr: number | null) => workersOf(piece("build", [{ ...job("building", "build"), pr } as Sign]), p, live(null), false, false)[0].facts.loop;
    expect(loop(7)).toContain("If it fails, the job needs your decision.");
    expect(loop(7)).not.toContain("second one");
    expect(loop(null)).toContain("a second one if the first fails");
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
