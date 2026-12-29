import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { TryItBody, TryItView } from "../components/TryItView";
import { itemsProblem } from "./editItems";
import { GROUPS, viewsOf } from "./projectTabs";
import { fixText, STEP, tryGroups, type Marks, type Try } from "./tryIt";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const item = (id: string, state: string, doneWhen?: string, more = {}) => ({ id, rowId: id, kind: "checkbox", state, text: `${id} Feed the llama`, doneWhen, ...more });
const p = {
  path: "/x",
  goals: { list: [{ id: "G1", text: "A happy llama", check: "the llama hums" }, { id: "G2", text: "Two llamas", check: null }], cited: {}, unknown: [] },
  items: [item("A1", "done"), item("A2", "done", "the llama ate"), item("A3", "todo", "the llama slept"), item("A4", "partial", "a llama cut…"), item("A5", "todo", "x", { kind: "codeTodo" })],
} as unknown as Project;
const at = "2026-12-28T12:00:00Z";
const none: Marks = { items: {}, goals: {}, unsure: false };
const html = (marks: Marks | null, masked = false, onAdd?: () => void) => renderToStaticMarkup(createElement(TryItBody, { p, marks, masked, onMark: () => {}, onItem: () => {}, onAdd }));
const row = (r: Partial<Try>): Try => ({ on: "item", id: "x", rowId: "A2", title: "A2 Feed", check: "it ate", ...r });

describe("the Try it page", () => {
  it("lists each goal and item with its check, and says when there is none", () => {
    expect(tryGroups(p).map((g) => [g.label, g.rows.map((r) => r.id)])).toEqual([
      ["Goals", ["G1", "G2"]], ["Done items", ["A2", "A1"]], ["Items in progress", ["A4"]], ["Items not started or blocked", ["A3"]],
    ]);
    const out = html(none);
    for (const t of ["G1: A happy llama", "Try: the llama hums", "no success check is written down", "Try: the llama ate", "no “Done when” is written down", "Not tried", "1 without a check"]) expect(out).toContain(t);
  });
  it("offers a mark only for a whole check, and none when the marks were not read", () => {
    expect(html(none).match(/aria-label="Passed: /g)).toHaveLength(3);
    expect(html(none)).toContain("does not have the whole check");
    expect(html(null)).not.toMatch(/Passed: |Not tried/);
  });
  it("shows each mark, and that a changed check has to be tried again", () => {
    const out = html({ items: { A2: { state: "pass", at }, A3: { state: "changed" } }, goals: { G1: { state: "fail", at } }, unsure: true });
    expect(out).toContain("Some of your marks are not shown");
    expect(html(none)).not.toContain("not shown");
    for (const t of ["✓ Passed, marked on 2026-12-28", "try it again", "✕ Failed, marked on 2026-12-28"]) expect(out).toContain(t);
    expect(out.match(/aria-pressed="true"/g)).toHaveLength(2);
  });
  it("takes no press while a mark is saved", () => {
    const out = renderToStaticMarkup(createElement(TryItBody, { p, marks: none, masked: false, busy: true, onMark: () => {}, onItem: () => {} }));
    expect(out.match(/<button[^>]*disabled=""[^>]*aria-pressed|<button[^>]*aria-pressed[^>]*disabled=""/g)).toHaveLength(6);
    expect(html(none)).not.toContain('disabled=""');
  });
  it("offers a new item for a fail: to add with Edit items on, else to copy", () => {
    const failed: Marks = { items: { A2: { state: "fail", at } }, goals: {}, unsure: false };
    const on = html(failed, false, () => {});
    expect(on).toContain("Add an item to fix this…");
    expect(on).not.toContain("Copy the item");
    const off = html(failed);
    expect(off).toContain('Fix A2 &quot;Feed the llama&quot;: it failed its check on 2026-12-28 (done when: the llama ate)');
    expect(off).toContain("Copy the item");
    expect(off).not.toContain("Add an item to fix this");
    expect(html(none, false, () => {})).not.toContain("Add an item");
  });
  it("hides the project's text and offers nothing under Hide private", () => {
    const out = html({ items: { A2: { state: "fail", at } }, goals: {}, unsure: false }, true, () => {});
    expect(out).not.toMatch(/llama|Add an item|Copy the item|aria-pressed/i);
    for (const t of ["A2: Private item", "✕ Failed"]) expect(out).toContain(t);
  });
  it("draws a long list in steps", () => {
    const long = { ...p, goals: undefined, items: Array.from({ length: STEP + 5 }, (_, n) => item(`B${n}`, "done", "it ate")) } as unknown as Project;
    const out = renderToStaticMarkup(createElement(TryItBody, { p: long, marks: none, masked: false, onMark: () => {}, onItem: () => {} }));
    expect(out.match(/<li>/g)).toHaveLength(STEP);
    expect(out).toContain("Show more (5 left)");
  });
  it("is in Plan, and has nothing for a repository that is not checked out", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("try");
    expect(renderToStaticMarkup(createElement(TryItView, { p: { ...p, remoteOnly: true }, masked: false, onItem: () => {} }))).toContain("not checked out here");
  });
});

describe("the new item for a fail", () => {
  it("can always be added as it is", () => {
    const all = [row({}), row({ check: "y".repeat(299) }), row({ check: "opens :) (done when: twice)" }), row({ rowId: null, title: `Feed \`the ${"very ".repeat(50)}big\` one` })];
    for (const r of all) expect(itemsProblem([fixText(r, at)])).toBeNull();
    // words that would be read as another check, or not as the same one
    expect(fixText(row({ rowId: null, title: "Read (done when: x) in rows" }), at)).toBe('Fix "Read": it failed its check on 2026-12-28 (done when: it ate)');
    // what the first item waits for is not what the new one waits for
    expect(fixText(row({ title: "A2: Sell bread, depends on A1" }), at)).toContain('Fix A2 "Sell bread": it');
    expect(fixText(row({ title: "A2 Sell depends on A1" }), at)).toContain('Fix A2 "Sell": it');
    expect(fixText(row({ title: "A2" }), at)).toContain("Fix A2: it");
    for (const check of ["src/**/*.ts builds", "`a` runs", "__tests__ pass"]) expect(fixText(row({ check }), at)).toBe('Fix A2 "Feed": it failed its check on 2026-12-28');
    expect(fixText(all[1], at)).toBe('Fix A2 "Feed": it failed its check on 2026-12-28');
    expect(fixText(all[3], at)).toMatch(/^Fix "Feed the very .*…": it failed its check on 2026-12-28 \(done when: it ate\)$/);
  });
});
