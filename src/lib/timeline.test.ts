import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { TimelineTables } from "../components/TimelineTables";
import { CHART, pinProject, progressLine, timelineNotes } from "./timeline";
import type { Timeline, TimelineItem, TimelinePoint } from "./types";

const DAY = 86400;
const point = (ts: number, done: number, todo: number): TimelinePoint => ({
  ts, sha: `s${ts}`, counts: { done, partial: 0, todo, blocked: 0 }, percent: Math.round((done / (done + todo)) * 100),
});
const item = (over: Partial<TimelineItem> = {}): TimelineItem => ({
  text: "secret row", rowId: "Q7", file: "ROADMAP.md", line: 3, doneAt: DAY, openSecs: DAY, leadTimeSecs: 7200, pulls: [7],
  source: "pulls", agents: [{ agent: "claude", role: "authored", confidence: "high" }], conflict: false, commitsUnread: false, ...over,
});
const timeline = (over: Partial<Timeline> = {}): Timeline => ({
  status: "ok", points: [point(0, 0, 4), point(DAY, 1, 3), point(4 * DAY, 4, 0)], done: [item()], limited: false, incomplete: false, github: "ok", pullsLimited: false, ...over,
});
const render = (t: Timeline, isPrivate = false, hidePrivate = false) =>
  renderToStaticMarkup(createElement(TimelineTables, { timeline: t, isPrivate, hidePrivate }));

describe("progressLine", () => {
  it("places days by time and holds progress until the next change", () => {
    const { dots, path } = progressLine(timeline().points);
    expect([dots[0].x, dots[2].x]).toEqual([CHART.left, CHART.width - CHART.right]);
    expect(dots[1].x - dots[0].x).toBeCloseTo((dots[2].x - dots[0].x) / 4, 0);
    expect(dots[0].y).toBeGreaterThan(dots[2].y);
    expect(path).toBe(`M${dots[0].x} ${dots[0].y}H${dots[1].x}V${dots[1].y}H${dots[2].x}V${dots[2].y}`);
    expect(dots[1].label).toBe("1970-01-02: 25% done, 1 of 4 items finished");
  });
  it("draws one day without dividing by zero", () => {
    expect(progressLine([point(0, 1, 1)]).dots[0].x).toBeGreaterThan(CHART.left);
    expect(progressLine([])).toEqual({ dots: [], path: "" });
  });
});

describe("timelineNotes", () => {
  it("says what is missing", () => {
    expect(timelineNotes(timeline(), false)).toEqual([]);
    expect(timelineNotes(timeline({ status: "no-tracker" }), false)[0]).toContain("No task list");
    expect(timelineNotes(timeline({ limited: true, incomplete: true, github: "off" }), false)).toHaveLength(3);
    expect(timelineNotes(timeline({ status: "error: /secret/path" }), true)[0]).not.toContain("secret");
  });
});

describe("notes and picking", () => {
  it("says when older pull requests were not read, and why a partial clone is not", () => {
    expect(timelineNotes(timeline({ pullsLimited: true }), false)[0]).toContain("when none they cite was read");
    const partial = timelineNotes(timeline({ status: "partial-clone", incomplete: true }), false);
    expect(partial).toHaveLength(1);
    expect(partial[0]).toContain("partial clone");
  });
  it("stays on the first project seen while a scan adds earlier ones", () => {
    expect(pinProject(null, [])).toBeNull();
    expect(pinProject(null, ["b"])).toBe("b");
    expect(pinProject("b", ["a", "b"])).toBe("b");
  });
});

describe("TimelineTables", () => {
  it("shows the agent with confidence in words, where it was read and the lead time", () => {
    const html = render(timeline());
    for (const s of ["secret row", "Claude authored", "High confidence", "from the pull request", "2 h", "#7", "<svg"]) expect(html).toContain(s);
  });
  it("says unknown, and when the finish date was not seen", () => {
    const html = render(timeline({ done: [item({ agents: [], source: "none", doneAt: null, pulls: [], leadTimeSecs: null })] }));
    expect(html).toContain("Unknown");
    expect(html).toContain("Not seen");
  });
  it("masks a private repository's rows while Hide private is on", () => {
    expect(render(timeline(), true, false)).toContain("secret row");
    const html = render(timeline(), true, true);
    expect(html).not.toContain("secret row");
    expect(html).toContain("Q7 — ");
  });
});
