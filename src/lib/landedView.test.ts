import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LandedList } from "../components/LandedView";
import type { Landed, LandedRow } from "./types";

// Every piece of repository text in this made-up fixture says "llama", so one match is one leak.
const row: LandedRow = {
  sha: "a".repeat(40), url: "https://github.com/llama/llama/pull/7", title: "Feed the llama", when: 0, commits: 1,
  how: { kind: "otherBranch", number: 7, base: "llama-branch" }, agents: [], bot: null, mergedBy: "unknown", checks: "failed", failedAfterMerge: false, cancelledAfterMerge: false,
  review: { people: "none", bots: "approved" }, attention: ["checksFailed", "riskyFiles"],
  items: [{ itemId: "i1", rowId: "PX-03", text: "PX-03 — Feed the llama", state: "todo", by: "id" }],
  files: { state: "checked", flags: [{ kind: "skipped-test", path: "src/llama.test.ts" }], note: null },
};
const page: Landed = { github: "ok", notes: [], defaultBranch: "llama-main", visibility: "private", rows: [row], older: null, itemsChecked: true };
const html = (masked: boolean, o: Partial<Landed> = {}, open = true) =>
  renderToStaticMarkup(createElement(LandedList, { landed: { ...page, ...o }, masked, filter: "changes", onFilter: () => {}, open: new Set(open ? [row.sha] : []), onToggle: () => {} }));

describe("Landed list", () => {
  it("masks titles, branch names, item text, file names and the link, and keeps the facts", () => {
    expect(html(false)).toMatch(/llama/i);
    const hidden = html(true);
    expect(hidden).not.toMatch(/llama/i);
    for (const t of ["PX-03 — Private item", "#7", "Checks failed", "Skips tests", "A bot approved", "No review", "1 commit"]) expect(hidden).toContain(t);
  });

  it("says what was not checked instead of passing it", () => {
    const out = html(false, {
      github: "noRemote", notes: ["Not checked: no GitHub remote"],
      rows: [{ ...row, url: null, how: { kind: "unknown", number: null, base: null }, checks: "unknown", attention: [], review: { people: "unknown", bots: "unknown" }, files: { state: "notChecked", flags: [], note: null } }],
    });
    for (const t of ["Not checked: no GitHub remote", "Checks not checked", "Review not checked", "The last change is not fully checked", "1 not checked", "<b>?</b>"]) expect(out).toContain(t);
    expect(out).not.toMatch(/Checks passed|No risky files|all clear/i);
  });

  it("says a check is running, what was not matched and what ran before the merge", () => {
    const pulled = { ...row, how: { kind: "pull" as const, number: 7, base: null }, checks: "passed" as const, attention: [], items: [] };
    expect(html(false, { rows: [pulled] })).toContain("Checks passed before merge");
    expect(html(false, { rows: [{ ...row, items: [] }] })).toContain("Linked items not checked");
    expect(html(false, { rows: [{ ...pulled, items: [{ itemId: "i2", rowId: null, text: "x", state: "todo", by: "pull" }] }] })).toContain("1 linked item without an id");
    const out = renderToStaticMarkup(createElement(LandedList, { landed: page, masked: false, filter: "changes", onFilter: () => {}, open: new Set([row.sha]), checking: new Set([row.sha]), onToggle: () => {} }));
    expect(out).toContain("Checking files…");
  });

  it("keeps rows closed until asked, as buttons that say so", () => {
    const closed = html(false, {}, false);
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).not.toContain("src/llama.test.ts");
  });
});
