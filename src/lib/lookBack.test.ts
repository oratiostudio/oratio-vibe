import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LookBackBody } from "../components/LookBackView";
import { lookedAt, unlisted, type LookBackPage } from "./lookBack";
import { GROUPS } from "./projectTabs";
import type { Item, Project } from "./types";

const item = (id: string, state: Item["state"]): Item => ({ id, text: id, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: id } as Item);
const project = { items: [item("a", "done"), item("b", "done"), item("c", "todo")], planned: { a: { milestone: "llama one" }, b: { milestone: "llama two" }, c: { milestone: "llama two" } } } as unknown as Project;
// Every word of the project or the owner says "llama", so one match is one leak.
const page = (more: Partial<LookBackPage> = {}): LookBackPage => ({
  unread: null, unsure: false,
  milestones: { "llama one": [
    { seq: 1, text: "llama first", at: "2026-12-28T12:00:00Z", rule: "- llama first", there: true },
    { seq: 2, text: "llama second", at: "2026-12-28T12:00:00Z", rule: "- llama second", there: false },
  ] },
  ...more,
});
const html = (p: LookBackPage | null, masked = false) =>
  renderToStaticMarkup(createElement(LookBackBody, { milestones: lookedAt(project), page: p, masked, busy: false, onAdd: async () => true, onTakeBack: () => {} }));

describe("the Look back page", () => {
  it("is a view of Plan", () => {
    expect(GROUPS.find((g) => g.id === "plan")!.views).toContain("lookback");
  });
  it("says which milestones are finished", () => {
    expect(lookedAt(project)).toEqual([
      { name: "llama one", done: 1, total: 1, finished: true },
      { name: "llama two", done: 1, total: 2, finished: false },
    ]);
  });
  it("counts a pasted list line without its marker", () => {
    expect(["- a", " 12) a", "- [ ] a", "-5", "1.5 s", "[ ] a", "-"].map(unlisted)).toEqual(["a", "a", "a", "-5", "1.5 s", "[ ] a", ""]);
  });
  it("takes a lesson only for a finished milestone, and shows each as a rule to copy", () => {
    const out = html(page());
    expect(out).toContain('aria-label="Lesson from llama one"');
    expect(out).not.toContain('aria-label="Lesson from llama two"');
    expect(out).toContain("- llama first</pre>");
    expect(out).toMatch(/This rule is in AGENTS\.md.*This rule is not in AGENTS\.md/);
    expect(out).toContain('aria-label="Take back the lesson: llama second"');
    // the app would refuse a lesson here, so none is offered
    expect(html(page({ unsure: true }))).not.toContain("<input");
  });
  it("says why AGENTS.md was not read, and offers no lesson before the lessons are there", () => {
    expect(html(page({ unread: "link" }))).toContain("it is a link");
    expect(html(null)).not.toContain("<input");
  });
  it("hides milestones and lessons under Hide private and offers nothing to press", () => {
    const out = html(page(), true);
    expect(out).not.toMatch(/llama|<input|<button|<pre|in AGENTS/);
    expect(out).toContain("Milestone 2");
  });
});
