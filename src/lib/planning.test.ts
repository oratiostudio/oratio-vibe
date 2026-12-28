import { describe, expect, it } from "vitest";
import { dueNote, dueRows, hasPlanned, milestones } from "./planning";
import { homeNeeds } from "./needs";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MilestonesView } from "../components/MilestonesView";
import type { Project } from "./types";

const item = (id: string, state: string) => ({ id, text: id, state, file: "ROADMAP.md", line: 1, rowId: null, refs: [], section: "" });
const project = {
  name: "app", path: "/p", items: [item("i0", "todo"), item("i1", "done"), item("i2", "partial"), item("i3", "todo")], prs: [], branches: [], sources: [], queue: { onHold: [] }, manifest: { state: "absent" },
  planned: { i0: { due: "2027-01-01", owner: "Ann", milestone: "v2" }, i1: { due: "2026-01-01", milestone: "v1" }, i2: { due: "2027-01-12" }, i3: { badDue: "soon" } },
} as unknown as Project;

describe("due dates", () => {
  it("says overdue, due soon or nothing", () => {
    expect(dueNote("2027-01-09", "2027-01-10")).toBe("overdue since 2027-01-09");
    expect(dueNote("2027-01-17", "2027-01-10")).toBe("due 2027-01-17");
    expect(dueNote("2027-01-18", "2027-01-10")).toBeNull();
  });

  it("lists unfinished items only, in Needs you too", () => {
    expect(dueRows(project, "2027-01-10").map((r) => r.item.id)).toEqual(["i0", "i2"]);
    expect(homeNeeds([project], null, "2027-01-10").dates.map((r) => r.note)).toEqual(["overdue since 2027-01-01, owner Ann", "due 2027-01-12"]);
  });

  it("groups by milestone, the earliest first and rows without one last", () => {
    expect(milestones(project).map((m) => [m.name, m.done, m.rows.length])).toEqual([["v1", 1, 1], ["v2", 0, 1], [null, 0, 2]]);
  });

  it("takes an acceptance check alone for no date, owner or milestone", () => {
    const only = { ...project, planned: { i0: { doneWhen: "it works" } } } as Project;
    expect(hasPlanned(only)).toBe(false);
    expect(milestones(only)).toEqual([]);
    expect(dueRows(only, "2027-01-10")).toEqual([]);
    expect(hasPlanned(project)).toBe(true);
  });

  it("hides texts, owners and milestone names under Hide private", () => {
    const html = renderToStaticMarkup(createElement(MilestonesView, { p: project, masked: true, onItem: () => {} }));
    expect(html).not.toContain("Ann");
    expect(html).not.toContain("v2");
    expect(html).toContain("Milestone 1");
  });
});
