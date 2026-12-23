import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SavedEntry } from "../components/LandedRecord";
import { SpotList } from "../components/SpotChecks";
import { flagText, groups, itemOf, noteTooLong, rateText, ratesWith, spotHeadline, spotSummary, unreadText } from "./spot";
import type { Item, RecordStatus, SpotPick, SpotReview, SpotVerdict } from "./types";

// Primer imports CSS, which the node test environment cannot load
vi.mock("@primer/react", () => {
  const Select = Object.assign(({ children, value }: { children: unknown; value: number }) => createElement("select", { defaultValue: value }, children as never), {
    Option: ({ children, value }: { children: unknown; value: number }) => createElement("option", { value }, children as never),
  });
  return { Select, Button: ({ children, disabled }: { children: unknown; disabled?: boolean }) => createElement("button", { disabled }, children as never) };
});

const status: RecordStatus = { file: "/data/llama.jsonl", changes: 1, approvals: 0, since: null, damaged: 0, damagedLines: [], unknownKinds: 0, truncated: false, warning: null };
// every piece of private text says "llama", so one match is one leak
const said = (o: Partial<SpotVerdict> = {}): SpotVerdict => ({ at: "2026-03-02T10:00:00Z", sha: "a".repeat(40), verdict: "fail", note: "llama note", rate: 10, why: "flagged", flags: ["checksFailed"], unknown: ["files"], ...o });
const pick = (n: string, o: Partial<SpotPick> = {}, verdicts: SpotVerdict[] = []): SpotPick => ({
  change: {
    recordedAt: "2026-03-01T10:00:00Z", sha: n.repeat(40), also: [], title: "Feed the llama", when: 1_772_000_000, commits: 2,
    how: { kind: "otherBranch", number: 7, base: "llama-dev" }, agents: [], bot: null, mergedBy: "same", checks: "failed", failedAfterMerge: null, cancelledAfterMerge: null,
    reviewPeople: "none", reviewBots: "none", items: [{ id: "EX-1", by: "id" }, { id: "#0123", by: "pull" }], files: null, partOf: null, attention: ["checksFailed"], corrections: [], verdicts,
  },
  why: "flagged", rate: 10, flags: ["checksFailed"], unknown: ["files"], waiting: true, url: "https://github.com/o/llama/pull/7", ...o,
});
const review = (o: Partial<SpotReview> = {}): SpotReview => ({ on: true, rate: 10, since: "2026-03-01T00:00:00Z", queue: [], done: [], passed: 0, failed: 0, notPicked: 0, unread: [], status, ...o });
const items = [{ id: "i1", rowId: "EX-1", hash: "ffff", text: "EX-1 llama export" }, { id: "i2", rowId: null, hash: "0123", text: "llama row" }] as unknown as Item[];
const show = (r: SpotReview, masked = false, notes = {}) => renderToStaticMarkup(createElement(SpotList, {
  review: r, items, branch: "main", masked, busy: false, notes, onNote: () => {}, onSet: () => {}, onDecide: () => {}, onItem: () => {}, onLanded: () => {}, onFiles: () => {},
}));

describe("what is said about spot checks", () => {
  it("never says all is well", () => {
    expect(spotHeadline(review())).toBe("No change is waiting for a spot check");
    expect(spotHeadline(review({ queue: [pick("a")] }))).toBe("1 change to check");
    expect(spotHeadline(review({ status: { ...status, truncated: true } }))).toBe("The list may be incomplete");
    expect(spotHeadline(review({ status: { ...status, warning: "locked" } }))).toBe("The list may be incomplete");
    expect(spotSummary(review({ passed: 2, notPicked: 4 }))).toBe("2 passed · 0 failed · 4 changes not picked and not looked at");
  });
  it("groups by why a change was picked, and leaves out empty groups", () => {
    const g = groups([pick("a", { why: "sample" }), pick("b"), pick("c", { why: "unclear" })]);
    expect(g.map((x) => [x.title, x.picks[0].change.sha[0]])).toEqual([["Needs a look", "b"], ["Could not be checked in full", "c"], ["Picked by the sample", "a"]]);
    expect(groups([])).toEqual([]);
  });
  it("names the periods that were not read", () => {
    const at = (d: number) => new Date(2026, 2, d, 12).getTime() / 1000;
    expect(unreadText(review())).toBe("");
    expect(unreadText(review({ unread: [{ from: at(1), to: at(3) }, { from: at(5), to: at(5) }] }))).toContain("from 2026-03-01 to 2026-03-03, on 2026-03-05");
  });
  it("offers the share in force, says it in words, and measures a note as the record does", () => {
    expect(ratesWith(15)).toEqual([0, 5, 10, 15, 20, 25, 50, 100]);
    expect([0, 10, 100].map(rateText)).toEqual(["Flagged changes only", "Flagged changes and 10% of the rest", "Every change"]);
    expect([noteTooLong("😀".repeat(2000)), noteTooLong("x".repeat(2001))]).toEqual([false, true]);
    expect([flagText("straight"), flagText("skipped-test"), flagText("someday")]).not.toContain(undefined);
  });
  it("finds the item a recorded id stands for", () => {
    expect([itemOf(items, "EX-1")?.id, itemOf(items, "#0123")?.id, itemOf(items, "EX-2")]).toEqual(["i1", "i2", undefined]);
  });
});

describe("the list", () => {
  it("offers to switch on, at 10%, and explains what it does", () => {
    const html = show(review({ on: false, since: null }));
    for (const t of ["Spot checks are off", "Switch on spot checks", "flagged changes and 10% of the rest"]) expect(html).toContain(t);
    expect(html).toContain('<option value="10" selected="">');
  });
  it("shows the four questions, what is not known, and both answers", () => {
    const html = show(review({ queue: [pick("b")] }));
    for (const t of ["What was asked?", "What changed?", "Was it tried?", "Anything unexpected?", "Its changed files were not checked", "Checks failed", "EX-1 llama export", "Check its files for risks", "✓ Pass", "✕ Fail"]) expect(html).toContain(t);
  });
  it("says that a checked change was flagged again, and keeps what was said before", () => {
    const html = show(review({ queue: [pick("b", {}, [said({ verdict: "pass", note: "" }), said()])] }));
    expect(html).toContain("Flagged since you last checked it");
    expect(html.indexOf("Spot check failed")).toBeLessThan(html.indexOf("replaced by a later one"));
  });
  it("hides every private word under Hide private", () => {
    const r = review({ queue: [pick("b")], done: [pick("c", { waiting: false }, [said()])], failed: 1, status: { ...status, warning: "llama is locked" } });
    expect(show(r)).toContain("llama");
    expect(show(r, true)).not.toContain("llama");
  });
  it("shows the verdict in the saved record, with its note masked", () => {
    const entry = (masked: boolean) => renderToStaticMarkup(createElement(SavedEntry, { e: { ...pick("b", {}, [said()]).change, kind: "change" }, branch: "main", masked }));
    expect(entry(false)).toContain("llama note");
    expect(entry(false)).toContain("Spot check failed");
    expect(entry(true)).not.toContain("llama");
  });
});
