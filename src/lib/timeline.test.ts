import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { TimelineTables } from "../components/TimelineTables";
import { agentCounts, changeText, durationUnit, MAX_WEEKS, median, percentChange, perWeek, pinProject, ticks, timelineNotes, weekStart } from "./timeline";
import { TimelineView } from "../components/TimelineView";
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
  status: "ok", points: [point(0, 0, 4), point(DAY, 1, 3), point(4 * DAY, 4, 0)], done: [item()], limited: false, incomplete: false, github: "ok", pullsLimited: false,
  merged: [{ number: 7, mergedAt: DAY, leadTimeSecs: 7200 }, { number: 8, mergedAt: 4 * DAY, leadTimeSecs: null }], mergedSince: null, ...over,
});
const render = (t: Timeline, isPrivate = false, hidePrivate = false) =>
  renderToStaticMarkup(createElement(TimelineTables, { timeline: t, isPrivate, hidePrivate, now: 9 * DAY }));

// 1970-01-01 was a Thursday, so these days start in the week of Monday 1969-12-29.
const NOW = 9 * DAY;

describe("figures", () => {
  it("says how percent done moved, over 7 days or since the first day", () => {
    const points = timeline().points;
    expect(percentChange(points, NOW)).toBe("+75 points in 7 days");
    expect(percentChange(points, 30 * DAY)).toBe("No change in 7 days");
    expect(percentChange(points, 4 * DAY)).toBe("+100 points since 1970-01-01");
    expect(percentChange([point(0, 1, 1)], DAY)).toBe("No earlier day to compare");
  });
  it("counts weeks from Monday and keeps the empty ones", () => {
    expect(weekStart(0)).toBe(-3 * DAY);
    expect(weekStart(4 * DAY)).toBe(4 * DAY);
    expect(perWeek([DAY, DAY, 18 * DAY], 0, 18 * DAY).map((w) => w.count)).toEqual([2, 0, 0, 1]);
    expect(perWeek([], 0, 700 * DAY)).toHaveLength(MAX_WEEKS);
  });
  it("starts axes at zero with whole steps", () => {
    expect(ticks(0)).toEqual([0, 1]);
    expect(ticks(3)).toEqual([0, 1, 2, 3]);
    expect(ticks(37)).toEqual([0, 10, 20, 30, 40]);
    expect([median([]), median([5, 1, 3]), median([1, 2])]).toEqual([null, 3, 1.5]);
    expect([durationUnit(600).word, durationUnit(5 * 3600).word, durationUnit(5 * DAY).word]).toEqual(["min", "h", "d"]);
  });
  it("describes the change from the row before", () => {
    const [a, b] = timeline().points;
    expect(changeText(a, undefined)).toBe("First day read");
    expect(changeText(b, a)).toBe("+1 done, -1 to do, +25 points");
    // the percent can stay while rows move between partly done and to do
    const moved = { ...a, counts: { done: 0, partial: 1, todo: 3, blocked: 0 } };
    expect(changeText(moved, a)).toBe("+1 partly done, -1 to do");
    expect(changeText(a, a)).toBe("No change in these figures");
  });
  it("groups finished items by authoring agent, unknown last", () => {
    const rows = agentCounts([item(), item(), item({ agents: [] }), item({ agents: [], source: "none" }), item({ agents: [], source: "none" }), item({ conflict: true })]);
    expect(rows).toEqual([{ name: "Claude", count: 2 }, { name: "More than one author", count: 1 }, { name: "Unknown", count: 3 }]);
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
  it("shows the progress table and the figures without opening anything", () => {
    const html = render(timeline());
    for (const t of ["Progress by day", "Change since the row below", "+1 done, -1 to do, +25 points", "+75 points in 7 days", "Pull requests merged", "in the last 30 days", "Median time to merge"]) expect(html).toContain(t);
    expect(html).not.toContain("Progress as a table");
  });
  it("gives each chart an accessible name, a legend and a value to read", () => {
    const html = render(timeline());
    for (const n of ["Percent done over time", "Items by status over time", "Items finished per week", "Pull requests merged per week", "Time to merge of 1 pull request, median 2 h"]) {
      expect(html).toContain(`aria-label="${n}. `);
    }
    for (const t of ["Partly done</li>", "Blocked</li>", "1970-01-05: 4 done, 0 partly done, 0 to do, 0 blocked", "#7, merged 1970-01-02: 2 h to merge", "Claude</span>", "Week of 1970-01-05: 0 items finished so far"]) expect(html).toContain(t);
  });
  it("says why a chart is empty instead of drawing it", () => {
    const html = render(timeline({ points: [], done: [], merged: [], github: "off" }));
    expect(html).not.toContain("tl-plot");
    expect(html).not.toContain("tl-figures");
    for (const t of ["no task list history to draw", "No finished item has a finish date yet", "GitHub PRs is off. Turn it on"]) expect(html).toContain(t);
  });
  it("says when the weekly charts leave older weeks out", () => {
    expect(render(timeline())).not.toContain("The last 26 weeks");
    const old = renderToStaticMarkup(createElement(TimelineTables, { timeline: timeline(), isPrivate: false, hidePrivate: false, now: 400 * DAY }));
    expect(old).toContain("The last 26 weeks");
  });
  it("says when merges are only whole from a date, and counts from there", () => {
    const html = render(timeline({ mergedSince: 2 * DAY }));
    expect(html).toContain("this starts on 1970-01-03");
    expect(html).toContain("since 1970-01-03");
    expect(html).toContain("Week of 1970-01-05: 1 merge so far");
  });
  it("counts a cut list only from where it is whole, in the figures too", () => {
    const html = render(timeline({ mergedSince: 2 * DAY }));
    expect(html).toContain("<dt>Pull requests merged</dt><dd><b>1</b><span>since 1970-01-03</span>");
    // the older merge is the only one with a time, so there is no median for this period
    expect(html).not.toContain("Median time to merge");
    expect(html).toContain("older merges can be missing");
  });
  it("does not claim there was never a merge when the list was cut", () => {
    for (const merged of [[], [{ number: 7, mergedAt: DAY, leadTimeSecs: 7200 }]]) {
      const html = render(timeline({ mergedSince: 2 * DAY, merged }));
      expect(html).toContain("was merged since 1970-01-03. Older ones are not read.");
      expect(html).not.toContain("No merged pull request was found");
    }
  });
  it("lists every chart value as text, not only behind the arrow keys", () => {
    const html = render(timeline());
    expect(html).toContain('aria-label="Time to merge of 1 pull request, median 2 h: all values"><li>#7, merged 1970-01-02: 2 h to merge</li>');
    expect(html).toContain("<li>Week of 1969-12-29: 1 merge</li>");
  });
  it("keeps a private repository's text out of the whole view, tooltips and tables included", () => {
    const html = render(timeline({ github: "error: secret/path", done: [item(), item({ line: 4 })] }), true, true);
    expect(html).not.toContain("secret");
  });
});

describe("TimelineView header", () => {
  const slots = (names: string[]) => Object.fromEntries(names.map((n) => [n, { data: { path: n, name: n } }])) as never;
  const head = (names: string[]) => renderToStaticMarkup(createElement(TimelineView, { slots: slots(names), useGh: false, hidePrivate: false }));
  it("puts the project picker beside the title, before Read again", () => {
    const html = head(["alpha", "beta"]);
    const at = ["<h2>Timeline</h2>", 'aria-label="Project"', "Read again", "About these figures"].map((s) => html.indexOf(s));
    expect(at.every((n, i) => n >= 0 && (!i || n > at[i - 1]))).toBe(true);
  });
  it("names the only project without a picker", () => {
    expect(head(["alpha"])).toContain("<strong>alpha</strong>");
  });
});
