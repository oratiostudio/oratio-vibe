import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LiveLanes, type Lane } from "../components/LiveLanes";
import { duration, elapsed, emptyNote, estimateText, privateRepository, pullKey, settled, stateMark, tokenText } from "./live";
import type { LiveJob, Project, PullView } from "./types";

const job = (over: Partial<LiveJob["job"]> = {}, feed: Partial<LiveJob["feed"]> | null = {}): LiveJob => ({
  job: { id: 3, repository: "o/a", itemId: "i7", state: "building", pr: 12, updatedAt: 500, ...over },
  createdAt: 0,
  feed: feed && {
    startedAt: 100, updatedAt: 200, sessionId: "s", model: "m", outcome: null, tokens: { input: 1000, output: 200, cacheCreation: 30, cacheRead: 4000 },
    estimatedUsdMicros: 1_500_000, estimateIncomplete: false, notContained: "not contained: no sandbox", stepCount: 25,
    steps: [{ at: 190, tool: "Edit", path: "src/secret.rs" }], ...feed,
  },
});

const view: PullView = {
  state: "open", checks: [{ name: "secret-check", state: "failed" }], checksNote: null,
  flags: [{ kind: "skipped-test", path: "src/secret.test.ts" }], filesNote: null,
};

const render = (lane: Lane, over: { useGh?: boolean; hideAmounts?: boolean } = {}) =>
  renderToStaticMarkup(createElement(LiveLanes, { lanes: [lane], now: 200, useGh: true, hideAmounts: false, ...over }));

describe("live words", () => {
  it("names states, time and tokens", () => {
    expect(stateMark("needs decision").word).toBe("Needs your decision");
    expect(stateMark("new state").word).toBe("new state");
    expect([duration(-1), duration(75), duration(3700), duration(90000)]).toEqual(["0s", "1m 15s", "1h 1m", "1d 1h"]);
    expect(tokenText(job().feed!.tokens, false)).toBe("1,230 tokens (input 1,000, output 200, cache creation 30), plus 4,000 cache reads");
    expect(tokenText(job().feed!.tokens, true)).not.toMatch(/\d/);
    expect(estimateText(1_500_000, true, false)).toBe("at least about $1.50 (estimate)");
    expect(estimateText(1_500_000, true, true)).not.toMatch(/\d/);
    expect(estimateText(null, false, false)).toBeNull();
  });

  it("stops the clock when the job stops", () => {
    expect(elapsed(job(), 1000)).toBe("15m 0s since the agent started");
    expect(elapsed(job({ state: "done" }), 1000)).toBe("6m 40s since the agent started");
    expect(elapsed(job({}, null), 90)).toBe("1m 30s since approval");
  });

  it("asks again about every pull request but a merged one read in full", () => {
    const merged: PullView = { ...view, state: "merged" };
    expect(settled(merged)).toBe(true);
    for (const open of [view, { ...view, state: "closed" as const }, { ...merged, checksNote: "x" }, { ...merged, filesNote: "x" }, { ...merged, checks: [{ name: "a", state: "pending" as const }] }]) {
      expect(settled(open)).toBe(false);
    }
  });

  it("says why there are no lanes", () => {
    expect(emptyNote({ type: "live", jobs: [], running: 0, truncated: false })).toBe("The runner has no jobs.");
    expect(emptyNote({ type: "live", jobs: [job()], running: 1, truncated: false })).toBeNull();
    expect(emptyNote({ type: "refused", reason: "off" })).toBe("The runner is off.");
    expect(emptyNote({ type: "refused", reason: "invalid" })).toMatch(/older than this app/);
    expect(emptyNote({ type: "refused", reason: "unavailable" })).toMatch(/records/);
    expect(pullKey(job({ pr: null }))).toBeNull();
  });

  it("treats a repository as private unless a scan says it is public", () => {
    const p = (remote: string, visibility: "public" | "private") =>
      ({ path: "/x", remote, manifest: { state: "valid", value: { visibility } } }) as unknown as Project;
    expect(privateRepository("o/a", [])).toBe(true);
    expect(privateRepository("o/a", [p("git@github.com:O/A.git", "public")])).toBe(false);
    expect(privateRepository("o/a", [p("https://github.com/o/a", "private")])).toBe(true);
    expect(privateRepository("o/a", [p("https://github.com/o/a-b", "public")])).toBe(true);
  });
});

describe("LiveLanes", () => {
  it("shows state, tokens, checks, flags, steps and the containment warning", () => {
    const html = render({ job: job(), masked: false, pull: { view } });
    for (const s of ["Building", "o/a", "i7", "PR #12", "secret-check", "failed", "Skips tests", "src/secret.test.ts", "src/secret.rs", "Steps (25, latest 1 shown)", "1,230 tokens", "$1.50", "not contained", "turn not finished"]) {
      expect(html).toContain(s);
    }
  });

  it("masks paths and check names for private repositories, and figures when amounts are hidden", () => {
    const html = render({ job: job(), masked: true, pull: { view } }, { hideAmounts: true });
    expect(html).not.toContain("secret");
    expect(html).not.toContain("1,230");
    expect(html).not.toContain("1.50");
    expect(html).toContain("Skips tests");
  });

  it("marks the estimate as too low while a turn is unfinished", () => {
    expect(render({ job: job(), masked: false })).toContain("at least about $1.50");
    expect(render({ job: job({}, { outcome: "succeeded" }), masked: false })).not.toContain("at least");
  });

  it("never reads missing information as clean", () => {
    const short = render({ job: job(), masked: false, pull: { view: { ...view, flags: [], filesNote: "gh could not read it" } } });
    expect(short).toContain("Flags may be missing");
    expect(short).not.toContain("No check-file or test flags");
    expect(render({ job: job(), masked: false }, { useGh: false })).toContain("turn on GitHub PRs");
    expect(render({ job: job({ pr: null }, null), masked: false })).toContain("No agent report");
  });
});
