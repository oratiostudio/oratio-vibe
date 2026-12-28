import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { BriefBody } from "../components/BriefView";
import { ChangePreview, ChangeWords, EditSwitch, GateNote, GoalEdit, ItemChoices, SavedNote, WordsField } from "../components/EditItems";
import { GoalsView } from "../components/GoalsView";
import { DecisionRows } from "../components/DecisionLog";
import { earlyText, firstPlace, type Gate, isHeld, itemLines, itemsProblem, placeKeys, placeText, savedText, wordsProblem } from "./editItems";
import type { Brief } from "./brief";
import type { LogRow } from "./decisions";
import type { Project } from "./types";

const gate = (over: Partial<Gate> = {}): Gate => ({ left: ["Are there tests? (missing)"], aside: null, underWay: true, ...over });

describe("editing items", () => {
  it("takes one item a line, without pasted list marks", () => {
    expect(itemLines("- [ ] One\n\n  * Two\nThree [x]\n**Bold** four\n[ ] Five")).toEqual(["One", "Two", "Three [x]", "**Bold** four", "Five"]);
    expect(itemsProblem(["a"])).toBeNull();
    expect(itemsProblem(Array(51).fill("a"))).toContain("At most 50");
    expect(itemsProblem(["é".repeat(301)])).toContain("One item is longer than 300");
  });
  it("names the places and starts where work is open", () => {
    const all = [{ file: "ROADMAP.md", after: 3, section: "Done", open: 0 }, { file: "ROADMAP.md", after: 9, section: "Now", open: 2 }, { file: "TODO.md", after: 1, section: null, open: 0 }];
    expect(all.map(placeText)).toEqual(['ROADMAP.md, under "Done"', 'ROADMAP.md, under "Now" (2 open)', "TODO.md, at the end"]);
    expect([firstPlace(all), firstPlace([all[0]]), firstPlace([])]).toEqual([1, 0, 0]);
    // the same names after lines came above, and one each for two sections of the same name
    expect(placeKeys(all.map((p) => ({ ...p, after: p.after + 5 })))).toEqual(placeKeys(all));
    expect(new Set(placeKeys([all[0], all[0]])).size).toBe(2);
  });
  it("holds new items until the needs are met or the owner set that aside", () => {
    const aside = { why: "Small fix", at: "" };
    expect([gate(), gate({ left: [] }), gate({ aside }), gate({ aside, underWay: false })].map(isHeld)).toEqual([true, false, false, true]);
    const html = (g: Gate) => renderToStaticMarkup(createElement(GateNote, { gate: g, onAside: async () => {} }));
    expect(html(gate())).toMatch(/New items wait[^]*Are there tests\?[^]*Set this aside/);
    expect(html(gate({ underWay: false }))).not.toContain("Set this aside");
    expect(html(gate({ aside }))).toMatch(/Small fix[^]*Make new items wait again/);
  });
  it("says that work was started early, only for work in progress", () => {
    const needs = [{ id: "tests", state: "missing" as const, detail: "", found: [] }, { id: "data", state: "notChecked" as const, detail: "", found: [] }];
    expect(earlyText({ state: "partial", kind: "checkbox" }, needs)).toBe("Started before the project was ready: 1 required thing is missing.");
    for (const [state, list] of [["todo", needs], ["partial", []], ["partial", undefined]] as const) expect(earlyText({ state, kind: "checkbox" }, list as typeof needs)).toBe("");
  });
  it("shows a change with words, not only with color", () => {
    const html = renderToStaticMarkup(createElement(ChangePreview, { change: { file: "ROADMAP.md", line: 4, above: ["# Now"], removed: ["- [ ] <b>One</b>"], added: ["- [x] <b>One</b>"], below: [""], digest: "d" } }));
    for (const has of ["ROADMAP.md</b>, line 4", "Taken out: ", "Added: ", "- [x] &lt;b&gt;One"]) expect(html).toContain(has);
  });
  it("offers only what the file can be made to say", () => {
    const html = renderToStaticMarkup(createElement(ItemChoices, { row: { state: "blocked", states: ["done"], priority: "P1", priorities: [], text: null, check: null }, busy: false, onState: () => {}, onPriority: () => {}, onKeep: () => {} }));
    expect([...html.matchAll(/<option[^>]*value="([^"]*)"/g)].map((m) => m[1])).toEqual(["done", "blocked", "P1"]);
    expect(html).toContain("only be changed in the file");
  });
  it("says that nothing is committed, and when the record has no line", () => {
    expect(savedText({ file: "ROADMAP.md", line: 4, notNoted: null })).toContain("not committed");
    expect(renderToStaticMarkup(createElement(SavedNote, { saved: { file: "R.md", line: 1, notNoted: "disk full" } }))).toContain("disk full");
    expect(renderToStaticMarkup(createElement(EditSwitch, { name: "Shop", edit: { on: false, set: async () => {}, error: null } }))).toMatch(/items of Shop[^]*nothing is committed/);
  });
  const edit = { on: true, set: async () => {}, error: null, useGh: false, lost: null, setLost: () => {}, onSaved: () => {} };
  it("says why new words cannot be shown yet", () => {
    expect(wordsProblem("New", "Old", 300, false)).toBeNull();
    expect(wordsProblem(" Old\n", "Old", 300, false)).toContain("Nothing is changed");
    expect(wordsProblem("é".repeat(301), "", 300, false)).toContain("At most 300");
    // a check can be taken away, a text cannot, and neither can a check that is not there
    expect([wordsProblem(" ", "Old", 300, true), wordsProblem(" ", "Old", 300, false), wordsProblem("", "", 300, true)]).toEqual([null, "Write what it should say.", "Write what it should say."]);
    expect(renderToStaticMarkup(createElement(WordsField, { label: "Text", hint: "h", rows: 3, to: "<b>x</b>", problem: "Too long", onTo: () => {} }))).toMatch(/&lt;b&gt;x[^]*role="alert"[^]*Too long/);
  });
  it("changes words only where the app can, and reads nothing before the click", () => {
    let reads = 0;
    const draw = (off: boolean) => renderToStaticMarkup(createElement(ChangeWords, { project: "/s", edit, button: "Change the text", label: "Text", hint: "h", max: 300, off, read: async () => { reads++; return { was: "" }; }, make: ({ was }: { was: string }, to: string) => ({ type: "notFor" as const, file: "D.md", was, to }) }));
    expect(draw(false)).toContain("<button");
    expect(draw(true)).toMatch(/only be changed in the file/);
    expect(draw(true)).not.toContain("<button");
    expect(reads).toBe(0);
  });
  it("offers to change goals and what it will not do only with the switch on and nothing hidden", () => {
    const goal = { id: "G1", text: "Fast", check: null, file: "GOALS.md", line: 1 };
    const p = { path: "/s", items: [], goals: { list: [goal], cited: {}, unknown: [] } } as unknown as Project;
    const goals = (masked: boolean, on: boolean) => renderToStaticMarkup(createElement(GoalsView, { p, masked, onItem: () => {}, edit: on ? edit : undefined }));
    expect([goals(false, true), goals(false, false), goals(true, true)].map((h) => h.includes("Change the goal: G1"))).toEqual([true, false, false]);
    const none = { goals: [], decisions: [], risks: [], purpose: null, users: null, withheld: false, leftOut: { goals: 0, decisions: 0, risks: 0, files: 0, unnamed: 0, atLeast: false }, missing: [], notChecked: [], sources: [], unread: [] };
    const brief = (notFor: Brief["notFor"], masked: boolean) => renderToStaticMarkup(createElement(BriefBody, { page: { brief: { ...none, notFor }, open: true }, masked, notForEdit: createElement(GoalEdit, { p, goal, edit }) }));
    const text = { text: "No tea", cut: false, file: "DESIGN.md", line: 2 };
    expect([brief(text, false), brief(text, true), brief(null, false)].map((h) => h.includes("Change the goal"))).toEqual([true, false, false]);
  });
  it("offers an answer only for an open decision that is not hidden, and only with the switch on", () => {
    const row = (over: Partial<LogRow>, state: "open" | "closed" = "open", kind: "decision" | "risk" = "decision"): LogRow => ({ project: "Shop", path: "/s", hidden: false, e: { kind, state, date: null, text: "Which oven?", answer: null, by: null, rowId: null, items: [], file: "DECISIONS.md", line: 3 }, ...over });
    const answer = { p: { path: "/s" } as Project, edit: { on: true, set: async () => {}, error: null, useGh: false, lost: null, setLost: () => {}, onSaved: () => {} } };
    const has = (r: LogRow, a?: typeof answer) => renderToStaticMarkup(createElement(DecisionRows, { rows: [r], answer: a })).includes("Answer: Which oven?");
    expect([has(row({}), answer), has(row({})), has(row({ hidden: true }), answer), has(row({}, "closed"), answer), has(row({}, "open", "risk"), answer)]).toEqual([true, false, false, false, false]);
  });
});
