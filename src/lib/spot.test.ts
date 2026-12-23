import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SavedEntry } from "../components/LandedRecord";
import { SpotList } from "../components/SpotChecks";
import { againText, canGoBack, emptyText, filesRunText, flagText, groups, itemOf, noteTooLong, rateText, ratesWith, readFiles, spotHeadline, spotSummary, unreadText } from "./spot";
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
const review = (o: Partial<SpotReview> = {}): SpotReview => ({ on: true, rate: 10, since: "2026-03-01T00:00:00Z", from: null, lastLanded: null, queue: [], done: [], passed: 0, failed: 0, notPicked: 0, unread: [], status, ...o });
const items = [{ id: "i1", rowId: "EX-1", hash: "ffff", text: "EX-1 llama export" }, { id: "i2", rowId: null, hash: "0123", text: "llama row" }] as unknown as Item[];
const show = (r: SpotReview, masked = false, notes = {}) => renderToStaticMarkup(createElement(SpotList, {
  review: r, items, branch: "main", masked, busy: false, notes, onNote: () => {}, onSet: () => {}, onDecide: () => {}, onItem: () => {}, onLanded: () => {}, onFiles: () => {}, onAllFiles: () => {},
}));

describe("what is said about spot checks", () => {
  it("never says all is well", () => {
    expect(spotHeadline(review())).toBe("No change is waiting for a spot check");
    expect(spotHeadline(review({ queue: [pick("a")] }))).toBe("1 change to check");
    expect(spotHeadline(review({ status: { ...status, truncated: true } }))).toBe("The list may be incomplete");
    expect(spotHeadline(review({ status: { ...status, warning: "locked" } }))).toBe("The list may be incomplete");
    for (const s of [{ damaged: 1 }, { unknownKinds: 1 }]) expect(spotHeadline(review({ status: { ...status, ...s } }))).toBe("The list may be incomplete");
    expect(spotHeadline(review(), true)).toBe("The list may be incomplete");
    expect(spotSummary(review({ passed: 2, notPicked: 4 }))).toBe("2 passed · 0 failed · 4 changes not picked and not looked at");
  });
  it("says why the list is empty, and only when it is", () => {
    const noon = (d: number) => new Date(2026, 2, d, 12);
    const secs = (d: number) => noon(d).getTime() / 1000;
    const r = review({ since: noon(20).toISOString(), lastLanded: secs(16) });
    expect(emptyText(r, false, noon(20).getTime())).toBe("Nothing has landed since you switched this on (today). The last change landed on 2026-03-16. The next change that is flagged or picked will show here.");
    expect(emptyText(r, false, noon(22).getTime())).toContain("since you switched this on (2026-03-20).");
    expect(emptyText({ ...r, from: secs(1), lastLanded: null }, false, noon(20).getTime())).toMatch(/^Nothing has landed since 2026-03-01\. The next/);
    expect(emptyText({ ...r, notPicked: 2 }, false, noon(22).getTime())).toBe("Of what landed since you switched this on (2026-03-20), nothing is left to look at.");
    // without GitHub only this computer's copy is known
    for (const o of [{}, { notPicked: 2 }]) {
      expect(emptyText({ ...r, ...o }, true)).toContain("GitHub was not asked");
      expect(emptyText({ ...r, ...o }, true)).not.toContain("Nothing has landed");
    }
    for (const o of [{ on: false }, { queue: [pick("a")] }]) expect(emptyText({ ...r, ...o })).toBe("");
    // never beside a list that may have holes
    expect(show(r)).toContain("Nothing has landed");
    for (const o of [{ unread: [{ from: secs(20), to: secs(21) }] }, { status: { ...status, damaged: 1 } }]) expect(show({ ...r, ...o })).not.toContain("Nothing has landed");
  });
  it("offers earlier changes until they are covered", () => {
    const now = Date.parse("2026-03-20T12:00:00Z"), day = 86_400;
    const r = review({ since: "2026-03-20T10:00:00Z" });
    expect(canGoBack(r, now)).toBe(true);
    expect(canGoBack({ ...r, from: now / 1000 - 30 * day }, now)).toBe(false);
    expect(canGoBack({ ...r, since: "2026-01-01T00:00:00Z" }, now)).toBe(false);
    expect(canGoBack({ ...r, on: false, since: null }, now)).toBe(false);
    expect(show(review({ on: false, since: null }))).toContain("Include the last 30 days");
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
    expect([0, 10, 100].map(rateText)).toEqual(["Flagged changes, no sample", "Flagged changes and 10% of the rest", "Every change"]);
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
  it("offers to check the files of several changes at once", () => {
    const two = ["b", "c"].map((n) => pick(n, { why: "unclear", flags: [] }));
    expect(show(review({ queue: two }))).toContain("Check the files of these 2");
    expect(show(review({ queue: two.slice(1) }))).not.toContain("Check the files of these");
  });
  it("passes over a change whose files cannot be read, and stops when something is wrong for all", async () => {
    const picks = ["a", "b", "c", "d", "e"].map((n) => pick(n));
    const run = (bad: string, got: () => { state: string; note?: string; recordWarning?: string }, step = () => true) =>
      readFiles(picks, async ({ change }) => (bad.includes(change.sha[0]) ? got() : { state: "ok" }), step);
    const no = () => ({ state: "notChecked", note: "Too large." });
    const one = await run("a", no);
    expect([...one.read.keys()].map((k) => k[0]).join("")).toBe("bcde");
    expect(filesRunText(one, 5)).toBe("Files checked for 4 of 5. 1 could not be checked: Too large.");
    expect(filesRunText(await run("abde", no), 5)).toBe("Files checked for 1 of 5. 4 could not be checked: Too large.");
    const three = await run("bcd", no);
    expect([three.read.size, three.failed, three.stopped]).toEqual([1, 3, true]);
    expect(filesRunText(three, 5)).toMatch(/Stopped before the end\.$/);
    expect(await run("b", () => ({ state: "ok", recordWarning: "not saved" }))).toMatchObject({ error: "not saved", stopped: true });
    expect(await run("b", () => { throw new Error("gone"); })).toMatchObject({ error: "gone", stopped: true });
    expect((await run("", no, () => false)).read.size).toBe(0);
  });
  it("says that a checked change was flagged again, and keeps what was said before", () => {
    const sha = "b".repeat(40);
    const html = show(review({ queue: [pick("b", {}, [said({ sha, verdict: "fail", note: "" }), said({ sha, verdict: "pass", flags: [] })])] }));
    expect(html).toContain("Flagged since you last checked it");
    expect(html.indexOf("Spot check passed")).toBeLessThan(html.indexOf("replaced by a later one"));
    expect(html).toMatch(/Spot check failed, [\d-]+ \(replaced by a later one\)/);
  });
  it("hides every private word under Hide private", () => {
    const r = review({ queue: [pick("b")], done: [pick("c", { waiting: false }, [said()])], failed: 1, status: { ...status, warning: "llama is locked" } });
    expect(show(r)).toContain("llama");
    expect(show(r, true)).not.toContain("llama");
  });
  it("says when only part of a change was checked, and which commit that was", () => {
    const part = pick("b", { why: "regrouped", flags: [] }, [said({ sha: "e".repeat(40) }), said({ sha: "b".repeat(40), verdict: "pass" })]);
    expect(againText(part)).toBe("Part of it failed a spot check");
    expect(againText({ ...part, change: { ...part.change, verdicts: [said({ sha: "e".repeat(40), verdict: "pass" })] } })).toBe("Checked before all of it was known");
    const html = show(review({ queue: [part] }));
    for (const t of ["Part of it was checked before (1)", "<code>eeeeeee</code>, now part of this change"]) expect(html).toContain(t);
    expect(html).not.toContain("replaced by a later one");
  });
  it("hides a note being written and does not save it unseen", () => {
    const sha = "b".repeat(40), r = review({ queue: [pick("b")] });
    expect(show(r, false, { [sha]: "llama draft" })).toContain("llama draft");
    const html = show(r, true, { [sha]: "llama draft" });
    expect(html).not.toContain("llama");
    expect(html).toContain('<button disabled="">✓ Pass</button>');
    expect(show(r, true)).toContain("<button>✓ Pass</button>");
  });
  it("shows the verdict in the saved record, with its note masked", () => {
    const entry = (masked: boolean) => renderToStaticMarkup(createElement(SavedEntry, { e: { ...pick("b", {}, [said()]).change, kind: "change" }, branch: "main", masked }));
    expect(entry(false)).toContain("llama note");
    expect(entry(false)).toContain("Spot check failed");
    expect(entry(true)).not.toContain("llama");
  });
});
