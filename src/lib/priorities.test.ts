import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ItemPriority, PrioritiesView } from "../components/PrioritiesView";
import { hasPlanned, milestones } from "./planning";
import { priorityOf, releases } from "./priorities";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const item = (id: string, line: number, more = {}) => ({ id, line, state: "todo", kind: "checkbox", file: "ROADMAP.md", rowId: null, text: `llama ${id}`, ...more });
const p = {
  items: [item("i0", 2, { rowId: "A1" }), item("i1", 3), item("i2", 5), item("i3", 6, { state: "done" }), item("i4", 1, { file: "TODO.md" }), item("i5", 0, { kind: "issue" }), item("i6", 7)],
  goals: { list: [{ id: "G1", text: "llama", check: null, file: "GOALS.md", line: 1 }], cited: { i0: ["G1"], i2: ["G1"] }, unknown: [{ item: "i1", goal: "G9" }] },
  planned: { i0: { goal: "G1", value: "high", effort: "small" }, i1: { goal: "G9", effort: "large" } },
  cuts: { "ROADMAP.md": 4 },
} as unknown as Project;
const html = (masked: boolean, project = p) => renderToStaticMarkup(createElement(PrioritiesView, { p: project, masked, onItem: () => {} }));
const missing = (id: string) => priorityOf(p, p.items.find((i) => i.id === id)!).missing;

describe("priorities", () => {
  it("puts open rows above and below the cut line of their file", () => {
    expect(releases(p).map((g) => [g.release, g.items.map((i) => i.id).join()])).toEqual([["first", "i0,i1"], ["later", "i2,i6"], ["unsaid", "i4"]]);
  });
  it("says what is missing or unknown", () => {
    expect(missing("i0")).toEqual([]);
    expect(missing("i1")).toEqual(["unknown goal G9", "no value"]);
    expect(missing("i2")).toEqual(["no value", "no effort"]);
    expect(missing("i4")).toEqual(["no goal", "no value", "no effort"]);
    // also in a project that has no list of goals
    const none = { ...p, goals: undefined } as unknown as Project;
    expect(priorityOf(none, p.items[0]).missing).toEqual(["unknown goal G1"]);
  });
  it("says so when there is no cut line", () => {
    expect(html(false)).not.toContain("No cut line");
    const none = { ...p, cuts: undefined };
    expect(html(false, none)).toContain("No cut line for the first release");
    expect(releases(none).map((g) => g.release)).toEqual(["unsaid"]);
  });
  it("hides the words of the files under Hide private and keeps ids and levels", () => {
    expect(html(false)).toContain("llama i0");
    const one = (id: string) => renderToStaticMarkup(createElement(ItemPriority, { p, it: p.items.find((i) => i.id === id)! }));
    for (const t of [html(true), one("i1")]) expect(t).not.toContain("llama");
    for (const t of ["A1", "G1", "high", "small", "unknown goal G9"]) expect(html(true)).toContain(t);
    expect(one("i0")).toContain("Goal G1 · value high · effort small");
    expect(one("i5")).toBe("");
  });
  it("is always offered, and makes no milestones", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("priorities");
    expect([hasPlanned(p), milestones(p)]).toEqual([false, []]);
  });
});
