import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Entries, FeedbackView } from "../components/FeedbackView";
import { checkedLines, itemLines, itemsProblem, waitingLines } from "./editItems";
import { chosenGoal, goalItem, MAX_FEEDBACK, NO_GOAL, tooLong, type Choice, type Entry } from "./feedback";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of text here says "llama", so one match is one leak.
const issue: Entry = { id: "issue 12", issue: 12, title: "Llama <img src=x onerror=alert(1)> **bold**", text: "Feed the llama\n[click](https://example.invalid)", cut: true, at: "2026-12-28T12:00:00Z", item: "Llama bold (issue 12)", words: "signs" };
const note: Entry = { id: "3f2a", issue: null, title: "", text: "The llama is blocked", cut: false, at: "2026-12-28T12:00:00Z", item: "Pasted feedback 3f2a", words: "named" };
const goals: Choice[] = [{ id: "G1", text: "A happy llama" }];
const html = (o: Partial<Parameters<typeof Entries>[0]> = {}) => renderToStaticMarkup(createElement(Entries, { label: "All", list: [issue, note], goals, masked: false, busy: false, ...o }));

describe("the Feedback page", () => {
  it("shows an outsider's words as text", () => {
    const out = html();
    expect(out).toContain("Llama &lt;img src=x onerror=alert(1)&gt; **bold**");
    expect(out).toContain("[click](https://example.invalid)");
    expect(out).not.toMatch(/<img|<a |<strong/);
    expect(out).toContain("The text goes on");
    expect(out.match(/signs of the title are left out/g)).toHaveLength(1);
    expect(out.match(/would mean something else/g)).toHaveLength(1);
  });
  it("makes no item before a goal is chosen", () => {
    const disabled = (out: string, label: string) => out.match(/<button[^>]*>/g)!.filter((b) => b.includes(label)).map((b) => b.includes('disabled=""'));
    expect(disabled(html({ onAdd: () => {} }), "Make an item")).toEqual([true, true]);
    expect(disabled(html(), "Copy the new item")).toEqual([true, true]);
    expect(disabled(html({ goals: [], onAdd: () => {} }), "Make an item")).toEqual([false, false]);
  });
  it("gives the text to copy while Edit items is off", () => {
    const off = html({ goals: [] });
    expect(off).toContain("Llama bold (issue 12)</pre>");
    expect(off).not.toContain("Make an item");
    expect(html({ goals: [], onAdd: () => {} })).not.toContain("Copy the item");
  });
  it("only offers to remove what was pasted", () => {
    expect(html()).not.toContain("Remove");
    expect(html({ list: [note], onRemove: () => {} })).toContain("Remove: Pasted 2026-12-28");
  });
  it("hides the words and offers nothing under Hide private", () => {
    const out = html({ masked: true, onAdd: () => {}, onRemove: () => {} });
    expect(out).not.toMatch(/llama|<button|<select/i);
    expect(out).toContain("Issue 12: Private item");
  });
  it("is in Plan, reads nothing without GitHub and has nothing for a repository that is not checked out", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("feedback");
    const view = (p: object, masked = false) => renderToStaticMarkup(createElement(FeedbackView, { p: { path: "/x", ...p } as unknown as Project, useGh: false, masked }));
    expect(view({})).toContain("the issues are not read");
    expect(view({}, true)).not.toContain("<textarea");
    expect(view({ remoteOnly: true })).toContain("not checked out here");
    expect(view({ remoteOnly: true })).not.toContain("<textarea");
  });
});

describe("a pasted text", () => {
  it("is not cut without a word", () => {
    expect(tooLong(` ${"🦙".repeat(MAX_FEEDBACK)} `)).toBe(0);
    expect(tooLong("x".repeat(MAX_FEEDBACK + 3))).toBe(3);
    const view = renderToStaticMarkup(createElement(FeedbackView, { p: { path: "/x" } as unknown as Project, useGh: false, masked: false }));
    expect(view).not.toMatch(/maxlength/i);
  });
});

describe("the new item", () => {
  it("is tied to the goal that was chosen", () => {
    expect(chosenGoal(undefined, goals)).toBe("");
    expect(chosenGoal("G1", goals)).toBe("G1");
    expect(chosenGoal("G9", goals)).toBe("");
    expect(chosenGoal(NO_GOAL, goals)).toBe(NO_GOAL);
    expect(chosenGoal(undefined, [])).toBe(NO_GOAL);
    expect(goalItem(issue, "G1")).toBe("Llama bold (issue 12) (goal: G1)");
    expect(goalItem(issue, NO_GOAL)).toBe("Llama bold (issue 12)");
  });
  it("keeps the goal at the end when Add items adds a check or an item to wait for", () => {
    const lines = itemLines(goalItem(issue, "G1"));
    const full = checkedLines(waitingLines(lines, ["A1"]), "it hums");
    expect(full).toEqual(["Llama bold (issue 12), depends on A1 (done when: it hums) (goal: G1)"]);
    expect(itemsProblem(full)).toBeNull();
    expect(checkedLines(["Sell (goal: G1) (value: high)"], "sold")).toEqual(["Sell (done when: sold) (goal: G1) (value: high)"]);
    expect(checkedLines(["Sell (goal: G1) today"], "sold")).toEqual(["Sell (goal: G1) today (done when: sold)"]);
    // white space in a mark that is not at the end must not make the search backtrack without end
    const long = `Sell${"\t(goal:\t)".repeat(5000)} x`;
    expect(checkedLines([long], "sold")).toEqual([`${long} (done when: sold)`]);
  });
});
