import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { onGithub, RecordLine, SavedEntry } from "../components/LandedRecord";
import { addRecordPage, auditRange, correctionLines, daysOf, presetDays, problemTexts, rangeText, readRecord, savedText, withApprovals } from "./record";
import type { RecordApproval, RecordChange, RecordPage, RecordStatus } from "./types";

const local = (y: number, m: number, d: number) => new Date(y, m - 1, d).getTime() / 1000;

describe("auditRange", () => {
  it("includes both days in local time, across a month end", () => {
    expect(auditRange("2026-03-01", "2026-03-31", "Europe/Lisbon")).toEqual({
      fromDay: "2026-03-01", toDay: "2026-03-31", timeZone: "Europe/Lisbon", fromSecs: local(2026, 3, 1), toSecs: local(2026, 4, 1),
    });
  });
  it("leaves an open side open", () => {
    expect(auditRange(null, null, "UTC")).toEqual({ fromDay: null, toDay: null, timeZone: "UTC", fromSecs: null, toSecs: null });
  });
});

describe("presetDays", () => {
  const today = new Date(2026, 2, 5);
  it("covers 30 days with both ends, the quarter so far, or everything", () => {
    expect(presetDays("month", today)).toEqual({ from: "2026-02-04", to: "2026-03-05" });
    expect(presetDays("quarter", today)).toEqual({ from: "2026-01-01", to: "2026-03-05" });
    expect(presetDays("quarter", new Date(2026, 11, 31)).from).toBe("2026-10-01");
    expect(presetDays("everything", today)).toEqual({ from: "", to: "" });
  });
});

const status: RecordStatus = { file: "/data/record/demo.jsonl", changes: 2, approvals: 1, since: null, damaged: 0, damagedLines: [], unknownKinds: 0, truncated: false, warning: null };

describe("what is said about the record", () => {
  it("counts what is saved and never says nothing about a record it could not read", () => {
    expect(savedText(status, false)).toContain("2 changes and 1 run approval so far.");
    expect(savedText(status, false)).not.toContain("by itself");
    expect(savedText(status, true)).toContain("by itself");
    const at = (remote: string | null) => onGithub({ remote });
    expect([at("git@github.com:o/a.git"), at("https://github.com/o/a"), at("https://gitlab.com/github.com/a"), at(null)]).toEqual([true, true, false, false]);
    expect(onGithub({ remote: "https://github.com/o/a", remoteOnly: true })).toBe(false);
    const empty = { ...status, changes: 0, approvals: 0 };
    expect(savedText(empty, false)).toContain("Nothing is saved yet.");
    expect(savedText({ ...empty, warning: "Not saved to the record: no room" }, false)).not.toContain("Nothing");
    expect(problemTexts({ ...status, damaged: 1, damagedLines: [4] })).toEqual(["1 line of the record is damaged and was not read (line 4). It is left in the file."]);
    const out = renderToStaticMarkup(createElement(RecordLine, { status, masked: false }));
    for (const t of ["/data/record/demo.jsonl", "not tamper-proof", "never deletes it", "by hand"]) expect(out).toContain(t);
  });
});

// Every piece of repository text here says "llama", so one match is one leak.
const change: RecordChange = {
  kind: "change", recordedAt: "2026-03-01T10:00:00Z", sha: "a".repeat(40), also: [], title: "Feed the llama", when: 1_772_000_000, commits: 1,
  how: { kind: "otherBranch", number: 7, base: "llama-dev" }, agents: [], bot: null, mergedBy: "same", checks: "cancelled",
  failedAfterMerge: null, cancelledAfterMerge: null, reviewPeople: "none", reviewBots: "none",
  items: [{ id: "EX-1", by: "id" }, { id: "#0123", by: "pull" }], files: { state: "checked", flags: { "skipped-test": 2 } }, partOf: null,
  attention: ["straight", "checksCancelled"],
  corrections: [{ at: "2026-03-02T10:00:00Z", changes: { title: { old: "llama one", new: "llama two" }, how: { old: null, new: { kind: "otherBranch", number: 7, base: "llama-dev" } }, checks: { old: "pending", new: "cancelled" } } }],
};
const approval: RecordApproval = {
  kind: "approval", runId: "demo-1", approvedAt: "2026-03-01T09:00:00Z", items: [{ id: "EX-1", hash: "h" }], held: 1,
  limits: { perItemMinutes: 30, runMinutes: null, perItemTokens: null, runTokens: 5000 }, imported: true,
};

describe("a session line found later", () => {
  it("is said in words, with none for an empty list", () => {
    expect(correctionLines({ at: "2026-03-02T10:00:00Z", changes: { runs: { old: [], new: ["0123456789abcdef"] } } }, null, true)).toEqual(["Sessions named: none → 0123456789abcdef"]);
  });
});

describe("the counts after a run approval", () => {
  it("takes the new count, keeps the last reading's warnings, and ignores a record that cannot be read", () => {
    const shown = { ...status, warning: "Not saved to the record: no room" };
    expect(withApprovals(shown, { ...status, approvals: 2, since: "2026-01-01T00:00:00Z" })).toEqual({ ...shown, approvals: 2, since: "2026-01-01T00:00:00Z" });
    expect(withApprovals(shown, { ...status, approvals: 0, warning: "could not be read" })).toBe(shown);
  });
});

describe("saved entries", () => {
  const html = (e: RecordChange | RecordApproval, masked: boolean) =>
    renderToStaticMarkup(createElement(SavedEntry, { e, branch: "llama-main", masked }));
  it("hides titles and branch names, in corrections too, and keeps the facts", () => {
    expect(html(change, false)).toMatch(/llama two/);
    const hidden = html(change, true);
    expect(hidden).not.toMatch(/llama/i);
    for (const t of ["Checks were cancelled", "EX-1, 1 linked item without an id", "Skips tests (2 files)", "1 correction", "Checks: Checks not finished → Checks were cancelled", "How it landed: not known →"]) expect(hidden).toContain(t);
    expect(hidden).not.toContain("Checks passed");
  });
  it("shows an approval with what was asked", () => {
    const out = html(approval, false);
    for (const t of ["Run approved: 1 item", "1 held back", "30 minutes per item, 5,000 tokens per run", "Copied from an earlier run record"]) expect(out).toContain(t);
  });
  it("lists nothing twice when pages shift", () => {
    const page: RecordPage = { status, entries: [change], total: 2, next: 1 };
    expect(addRecordPage(page, { ...page, entries: [change, approval], next: null }).entries).toEqual([change, approval]);
    expect(correctionLines(change.corrections[0], null, false)).toContain("Title: llama one → llama two");
  });
});

describe("the saved record and the export form", () => {
  const second: RecordChange = { ...change, sha: "b".repeat(40) };
  const first: RecordPage = { status, entries: [change], total: 2, next: 1 };
  const last: RecordPage = { status, entries: [second], total: 2, next: null };
  const broken: RecordPage = { status: { ...status, warning: "The record could not be read: busy" }, entries: [], total: 0, next: null };

  it("keeps what is shown, and the way to older entries, when a page cannot be read", async () => {
    const kept = addRecordPage(first, broken);
    expect([kept.entries, kept.total, kept.next, kept.status.warning]).toEqual([[change], 2, 1, broken.status.warning]);
    expect((await readRecord(async () => broken, first)).entries).toEqual([change]);
    const later = await readRecord(async (o) => (o ? broken : first), { ...first, entries: [change, second] });
    expect(later.entries).toEqual([change, second]);
    expect(later.status.warning).toBe(broken.status.warning);
  });
  it("reads again as far as was shown", async () => {
    const pages = async (o: number) => (o ? last : first);
    expect((await readRecord(pages, null)).entries).toEqual([change]);
    expect((await readRecord(pages, { ...first, entries: [change, second] })).entries).toEqual([change, second]);
  });
  it("works a preset out when it is used and names the range of a saved file", () => {
    expect(daysOf("month", new Date(2026, 2, 6)).to).toBe("2026-03-06");
    expect(rangeText({ from: "2026-01-01", to: "" })).toBe("2026-01-01 to now");
    expect(rangeText({ from: "", to: "" })).toBe("everything recorded");
  });
  it("shows no path or reason of this computer when private things are hidden", () => {
    const line = renderToStaticMarkup(createElement(RecordLine, { status: { ...status, file: "/home/llama/x.jsonl", warning: "/home/llama: no room" }, masked: true }));
    expect(line).not.toContain("llama");
    expect(line).toContain("The reason is hidden");
  });
});
