import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ApprovalConfirm, ApprovalList, listingFor } from "../components/ApproveItem";
import { LiveLanes, RunnerControls, type Lane } from "../components/LiveLanes";
import { AuditLog } from "../components/AuditLog";
import { doneNote, duration, elapsed, emptyNote, estimateText, jobControls, listingNote, privateRepository, pullKey, refusedNote, settled, stateMark, tokenText } from "./live";
import type { LiveJob, Project, PullView, RunnerControl } from "./types";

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
    expect(emptyNote({ type: "live", jobs: [], running: 0, truncated: false, stopped: false, repositories: [], paused: [] })).toBe("The runner has no jobs.");
    expect(emptyNote({ type: "live", jobs: [job()], running: 1, truncated: false, stopped: false, repositories: [], paused: [] })).toBeNull();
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
    for (const s of ["Building", "o/a", "i7", "PR #12", "secret-check", "failed", "Skips tests", "src/secret.test.ts", "src/secret.rs", "Steps (25, latest 1 shown)", "1,230 tokens", "$1.50", "not contained", "agent run not finished"]) {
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

/** Every button of a tree of plain function components. */
function buttons(node: unknown): { label: string; click: () => void; disabled: boolean }[] {
  if (Array.isArray(node)) return node.flatMap(buttons);
  const el = node as { type?: unknown; props?: Record<string, unknown> } | null;
  if (!el?.props) return [];
  if (typeof el.type === "function") return buttons((el.type as (p: unknown) => unknown)(el.props));
  if (el.type === "button") return [{ label: renderToStaticMarkup(el as never), click: el.props.onClick as () => void, disabled: !!el.props.disabled }];
  return buttons(el.props.children);
}

const clicked = (tree: unknown) => {
  const found = buttons(tree);
  found.forEach((b) => b.click());
  return found;
};

describe("runner controls", () => {
  it("offers only what a job's state can take", () => {
    expect(jobControls("building")).toEqual({ stop: true, again: false });
    expect(jobControls("parked")).toEqual({ stop: false, again: true });
    expect(jobControls("failed")).toEqual({ stop: true, again: true });
    for (const s of ["done", "merged"]) expect(jobControls(s)).toEqual({ stop: false, again: false });
  });

  it("sends the job's controls", () => {
    const sent: RunnerControl[] = [];
    const lanes = [{ job: job({ state: "needs decision" }), masked: false }];
    clicked(createElement(LiveLanes, { lanes, now: 0, useGh: false, hideAmounts: false, send: (c) => sent.push(c) }));
    expect(sent).toEqual([{ type: "stop", job: 3 }, { type: "start", job: 3 }]);
  });

  it("sends the global stop, its lifting and each repository's pause", () => {
    const sent: RunnerControl[] = [];
    const props = { repositories: ["o/a", "o/b"], paused: ["o/b"], masked: () => false, send: (c: RunnerControl) => sent.push(c), busy: false };
    clicked(createElement(RunnerControls, { ...props, stopped: false }));
    expect(sent).toEqual([{ type: "stopAll" }, { type: "pause", repository: "o/a" }, { type: "resume", repository: "o/b" }]);
    const html = renderToStaticMarkup(createElement(RunnerControls, { ...props, stopped: true }));
    expect(html).toContain("Stopped: agents start no new work");
    expect(html).toContain("Undo Stop all");
    expect(html).not.toContain("■ Stop all");
    expect(html).toContain("Paused");
    expect(buttons(createElement(RunnerControls, { ...props, stopped: false, busy: true })).every((b) => b.disabled)).toBe(true);
  });

  it("says why a control was refused", () => {
    expect(refusedNote({ type: "start", job: 3 }, { type: "refused", reason: "notPossible" })).toBe("Retry job 3: the job's state does not allow it.");
    expect(refusedNote({ type: "pause", repository: "o/a" }, { type: "refused", reason: "off" })).toBe("Pause o/a: the runner is off.");
    expect(refusedNote({ type: "stopAll" }, { type: "refused", reason: "invalid" })).toMatch(/^Stop all: .*older than this app/);
  });

  it("confirms a stop that the next read cannot show", () => {
    const shown = { type: "live", jobs: [], running: 0, truncated: false, stopped: true, repositories: [], paused: [] } as const;
    expect(doneNote({ type: "stopAll" }, { type: "refused", reason: "off" })).toBe("Stop all is on.");
    expect(doneNote({ type: "stopAll" }, { ...shown, jobs: [], repositories: [], paused: [] })).toBeNull();
    expect(doneNote({ type: "stop", job: 3 }, { type: "refused", reason: "off" })).toBeNull();
    expect(doneNote(null, null)).toBeNull();
  });

  it("shows the audit log, with owner actions that belong to no job", () => {
    const entries = [
      { id: 2, at: 0, action: "stop all", job: null, repository: null, state: null, reason: null },
      { id: 1, at: 0, action: "failed", job: 3, repository: "o/a", state: "failed", reason: "agent error" },
    ];
    const html = renderToStaticMarkup(createElement(AuditLog, { entries, truncated: true, masked: () => true }));
    for (const s of ["stop all", "all", "Failed", "agent error", "o/a · 🔒", "Older entries are not shown"]) expect(html).toContain(s);
    expect(renderToStaticMarkup(createElement(AuditLog, { entries: [], truncated: false, masked: () => false }))).toContain("No changes recorded");
  });
});

describe("approving an item", () => {
  const item = { itemId: "i1", text: "Add the export button", line: 4, section: "Plan", digest: "d1" };
  const listing = {
    type: "candidates" as const, repository: "o/a", file: "ROADMAP.md", branch: "main", prompt: "abcdef0123456789",
    items: [item, { ...item, itemId: "i2", line: 5, digest: null }], truncated: true,
  };

  it("only chooses from the list, and offers nothing for a row that cannot be shown", () => {
    const chosen: string[] = [];
    const found = clicked(createElement(ApprovalList, { listing, onChoose: (i) => chosen.push(i.itemId), busy: false }));
    expect(found).toHaveLength(1);
    expect(chosen).toEqual(["i1"]);
    const html = renderToStaticMarkup(createElement(ApprovalList, { listing, onChoose: () => {}, busy: false }));
    expect(html).toContain("Cannot be approved");
    expect(html).toContain("Later items are not shown");
  });

  it("shows the whole row and what it binds to, and sends the approval only on confirm", () => {
    const sent: RunnerControl[] = [];
    let cancelled = 0;
    const props = { listing, item, onConfirm: (c: RunnerControl) => sent.push(c), onCancel: () => { cancelled++; }, busy: false };
    const html = renderToStaticMarkup(createElement(ApprovalConfirm, props));
    for (const s of ["Add the export button", "o/a", "ROADMAP.md line 4 on main", "abcdef012345", "which starts only while"]) expect(html).toContain(s);
    const two = { ...item, text: "| A1 | Web | Export | todo |\nDone when: it opens" };
    // The check keeps its own line.
    expect(renderToStaticMarkup(createElement(ApprovalConfirm, { ...props, item: two }))).toContain(`<blockquote style="white-space:pre-line">${two.text}</blockquote>`);
    expect(sent).toEqual([]);
    const [approve, cancel] = buttons(createElement(ApprovalConfirm, props));
    cancel.click();
    expect([cancelled, sent.length]).toEqual([1, 0]);
    approve.click();
    expect(sent).toEqual([{ type: "approve", repository: "o/a", file: "ROADMAP.md", itemId: "i1", digest: "d1" }]);
    expect(buttons(createElement(ApprovalConfirm, { ...props, busy: true })).every((b) => b.disabled)).toBe(true);
  });

  it("shows what was read only under the repository it was read from", () => {
    expect(listingFor(listing, "o/a")).toBe(listing);
    expect(listingFor(listing, "o/b")).toBeNull();
    expect(listingFor(null, "o/a")).toBeNull();
  });

  it("says what happened", () => {
    const approve: RunnerControl = { type: "approve", repository: "o/a", file: "ROADMAP.md", itemId: "i1", digest: "d1" };
    expect(refusedNote(approve, { type: "refused", reason: "changed" })).toMatch(/^Approve o\/a: .*changed since you read it/);
    expect(doneNote(approve, null)).toMatch(/starts only while project-runner run runs/);
    expect(listingNote({ type: "refused", reason: "noToken" })).toMatch(/token set/);
    expect(listingNote({ type: "refused", reason: "invalid" })).toMatch(/Markdown file/);
  });
});
