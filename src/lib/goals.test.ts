import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { GoalsView } from "../components/GoalsView";
import { goalRows, hasGoals, progressText, withoutGoal } from "./goals";
import { viewsOf, groupOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const item = (id: string, state: string, rowId: string | null = null) => ({ id, state, rowId, text: `llama ${id}` });
const p = {
  items: [item("i0", "done"), item("i1", "todo", "A1"), item("i2", "todo"), item("i3", "done"), item("i4", "blocked")],
  goals: {
    list: [{ id: "G1", text: "Fast llama", check: "llama under 1 s", file: "GOALS.md", line: 1 }, { id: "G2", text: "Calm llama", check: null, file: "GOALS.md", line: 2 }],
    cited: { i0: ["G1"], i1: ["G1"] }, unknown: [{ item: "i2", goal: "G9" }],
  },
} as unknown as Project;
const html = (masked: boolean, project = p) => renderToStaticMarkup(createElement(GoalsView, { p: project, masked, onItem: () => {} }));

describe("goals", () => {
  it("counts the items that name a goal, and lists the unfinished ones that name none", () => {
    expect(goalRows(p).map((r) => [r.goal.id, r.items.map((i) => i.id).join(), progressText(r)])).toEqual([["G1", "i1,i0", "1 of 2 items done"], ["G2", "", "No item names it"]]);
    expect(withoutGoal(p).map((i) => i.id)).toEqual(["i2", "i4"]);
  });
  it("shows the check, a missing one and an unknown goal", () => {
    for (const t of ["llama under 1 s", "not written down", "names G9", "2 unfinished items name no goal"]) expect(html(false)).toContain(t);
  });
  it("hides texts under Hide private and keeps ids and counts", () => {
    expect(html(true)).not.toContain("llama");
    for (const t of ["G1", "A1", "1 of 2 items done", "An item names G9"]) expect(html(true)).toContain(t);
  });
  it("keeps the page for a project without goals, which says it is blank", () => {
    const define = groupOf("goals");
    for (const none of [{ items: p.items }, { items: p.items, goals: { list: [], cited: {}, unknown: [] } }] as unknown as Project[]) {
      expect([hasGoals(none), withoutGoal(none).length, viewsOf(define).includes("goals")]).toEqual([false, 0, true]);
      expect(renderToStaticMarkup(createElement(GoalsView, { p: { ...none, path: "/x" }, masked: false, onItem: () => {} }))).toContain("No goals are written down.");
    }
  });
});
