import { describe, expect, it } from "vitest";
import { refreshPage, addPage, boundText, filesNote, filesNumber, headline, inFilter, landedCounts, landedMasked, unreadFor, withFiles, landedProblem, botsText, peopleMark } from "./landed";
import type { Landed, LandedRow } from "./types";

const row = (o: Partial<LandedRow> = {}): LandedRow => ({
  sha: "a", url: null, title: "t", when: 0, commits: 1, how: { kind: "pull", number: 1, base: null }, agents: [], bot: null,
  mergedBy: "same", checks: "passed", failedAfterMerge: false, cancelledAfterMerge: false, review: { people: "approved", bots: "none" }, items: [], attention: [],
  files: { state: "checked", flags: [], note: null }, ...o,
});
const unknown = row({ how: { kind: "unknown", number: null, base: null }, checks: "unknown", review: { people: "unknown", bots: "unknown" } });
const direct = row({ sha: "b", how: { kind: "direct", number: null, base: null }, checks: "none", review: { people: "none", bots: "none" } });

describe("Landed summary", () => {
  it("counts what was read and never counts unknown as good or bad", () => {
    expect(landedCounts([row(), direct, unknown], true)).toEqual({ changes: 3, straight: 1, checks: 1, noReview: 1, noItem: 2, notRead: 1 });
    for (const f of ["straight", "checks", "noReview"] as const) expect(inFilter(unknown, f, true)).toBe(false);
  });
  it("counts no unlinked rows when there are no work items", () => {
    expect(landedCounts([row()], false).noItem).toBeNull();
    expect(inFilter(row(), "noItem", false)).toBe(false);
  });
  it("flags a row once its files show a risk", () => {
    const flagged = withFiles(direct, { state: "checked", flags: [{ kind: "skipped-test", path: "a" }], note: null });
    expect(flagged.attention).toEqual(["riskyFiles"]);
    expect(withFiles(flagged, { state: "checked", flags: [], note: null }).attention).toEqual([]);
  });
  it("adds an older page without repeating a change, and keeps what was missing", () => {
    const page = (o: Partial<Landed>): Landed => ({ github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows: [], older: null, itemsChecked: true, ...o });
    const all = addPage(page({ rows: [row()], older: "x" }), page({ github: "off", notes: ["n"], rows: [row({ sha: "c" }), direct] }));
    expect(all.rows.map((r) => r.sha)).toEqual(["a", "b"]);
    expect([all.github, all.notes, all.older]).toEqual(["partial", ["n"], null]);
  });
  it("keeps the older changes askable after an empty page, and keeps the stricter privacy", () => {
    const page = (o: Partial<Landed>): Landed => ({ github: "ok", notes: [], defaultBranch: "main", visibility: "private", rows: [], older: null, itemsChecked: true, ...o });
    const all = addPage(page({ rows: [row()], older: "x" }), page({ github: "rateLimited", visibility: "unknown", defaultBranch: null }));
    expect([all.older, all.visibility, all.defaultBranch]).toEqual(["x", "private", "main"]);
  });
});

describe("Landed edge cases", () => {
  const page = (o: Partial<Landed> = {}): Landed => ({ github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows: [row()], older: "x", itemsChecked: true, ...o });
  const side = row({ sha: "s", how: { kind: "otherBranch", number: 2, base: "develop" } });
  const notChecked = { state: "notChecked" as const, flags: [], note: null };

  it("counts a change that reached the default branch from another branch as straight, with its items unread", () => {
    expect([inFilter(side, "straight", true), inFilter(side, "noItem", true), unreadFor([side], "noItem")]).toEqual([true, false, 1]);
  });
  it("counts a failure on the merged commit with the failed checks", () => {
    expect(inFilter(row({ failedAfterMerge: true }), "checks", true)).toBe(true);
    expect(inFilter(row({ checks: "cancelled" }), "checks", true)).toBe(true);
  });
  it("forgets what a failed older page said once it is read", () => {
    const failed = addPage(page(), page({ github: "rateLimited", notes: ["Not checked: rate"], rows: [], older: null }));
    expect([failed.older, failed.notes, failed.olderNotes, failed.github]).toEqual(["x", [], ["Not checked: rate"], "ok"]);
    const read = addPage(failed, page({ rows: [direct], older: null }));
    expect([read.notes, read.olderNotes, boundText(read)]).toEqual([[], undefined, "All 2 changes, back to 1970-01-01."]);
  });
  it("offers to open rows only when that can read their files", () => {
    const rows = [row({ files: notChecked }), row({ files: { state: "partial", flags: [], note: "n" } })];
    expect(filesNote(page({ rows }))).toBe("Files are not checked for 1 of 2. Open a row to check them. Files are checked only in part for 1 of 2.");
    expect(filesNote(page({ rows, github: "off" }))).not.toContain("Open a row");
    expect(filesNote(page())).toBe("");
  });
  it("reads files by number only for a pull request into the default branch", () => {
    expect([filesNumber(row()), filesNumber(side), filesNumber(direct)]).toEqual([1, null, null]);
  });
  it("calls an empty repository empty with lookups off too", () => {
    expect(headline(page({ rows: [], github: "noRemote", notes: ["Not checked: no GitHub remote", "No commits yet"] }))).toBe("Nothing has landed yet");
  });
});

describe("Landed wording", () => {
  const page = (o: Partial<Landed> = {}): Landed => ({ github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows: [row()], older: null, itemsChecked: true, ...o });
  it("claims all changes only when nothing is older or missing", () => {
    expect(boundText(page())).toBe("The only change, back to 1970-01-01.");
    expect(boundText(page({ rows: [row(), direct] }))).toContain("All 2 changes");
    for (const o of [{ older: "x" }, { github: "off" as const }, { notes: ["shallow"] }]) expect(boundText(page(o))).toContain("The last change");
  });
  it("never says nothing is flagged without saying what was not checked", () => {
    expect(headline(page())).toBe("Nothing flagged in the last 1 change");
    const unchecked = row({ files: { state: "notChecked", flags: [], note: null } });
    for (const r of [unchecked, row({ checks: "pending" }), unknown]) expect(headline(page({ rows: [r] }))).toBe("The last change is not fully checked");
    expect(headline(page({ rows: [unchecked, unknown] }))).toBe("None of the last 2 changes is fully checked");
    expect(headline(page({ rows: [row(), unchecked] }))).toBe("Nothing flagged in the last 2 changes; 1 not fully checked");
    expect(headline(page({ rows: [row({ attention: ["straight"] }), unchecked] }))).toBe("1 of the last 2 changes needs a look; 1 not fully checked");
  });
  it("tells an empty repository from one that could not be read", () => {
    expect(headline(page({ rows: [], notes: ["No commits yet"] }))).toBe("Nothing has landed yet");
    expect(headline(page({ rows: [], github: "unreadable" }))).toBe("Nothing could be listed");
  });
  it("counts what a summary number cannot tell", () => {
    expect(["changes", "straight", "checks", "noReview", "noItem"].map((f) => unreadFor([row(), unknown], f as never))).toEqual([0, 1, 1, 1, 1]);
  });
  it("masks on the scan's answer or on GitHub's", () => {
    expect([landedMasked(true, true, "public"), landedMasked(true, false, "private"), landedMasked(true, false, "internal")]).toEqual([true, true, true]);
    expect([landedMasked(true, false, "unknown"), landedMasked(false, true, "private")]).toEqual([false, false]);
  });
});

describe("refreshPage", () => {
  const row = (sha: string, state: "checked" | "notChecked" = "notChecked") => ({ sha, how: { kind: "direct", number: null, base: null }, files: { state, flags: [], note: null }, attention: [] }) as unknown as LandedRow;
  const page = (rows: LandedRow[], more: Partial<Landed> = {}) => ({ github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows, older: "next", itemsChecked: false, ...more }) as Landed;
  const shas = (l: Landed) => l.rows.map((r) => r.sha);

  it("keeps older pages under a newer first page, each change once", () => {
    const shown = page([row("c"), row("b"), row("a")], { olderKept: true, older: "end" });
    const out = refreshPage(shown, page([row("d"), row("c"), row("b")]));
    expect(shas(out)).toEqual(["d", "c", "b", "a"]);
    expect(out.older).toBe("end");
  });

  it("lets older pages go rather than show a gap, and takes the new page when none were loaded", () => {
    const shown = page([row("b"), row("a")], { olderKept: true, older: "end" });
    expect(shas(refreshPage(shown, page([row("f"), row("e")])))).toEqual(["f", "e"]);
    expect(shas(refreshPage(page([row("b"), row("a")]), page([row("c"), row("b")])))).toEqual(["c", "b"]);
  });

  it("keeps the files already read for a row", () => {
    const out = refreshPage(page([row("a", "checked")]), page([row("a")]));
    expect(out.rows[0].files.state).toBe("checked");
  });
});

it("does not treat a computer without gh as a failed read", () => {
  expect((["ok", "off", "noRemote", "noGh"] as const).map(landedProblem)).toEqual([undefined, undefined, undefined, undefined]);
  expect((["partial", "notSignedIn", "rateLimited", "unreadable"] as const).map(landedProblem)).toEqual(["partial", "failed", "failed", "failed"]);
});

describe("approval of an earlier commit", () => {
  it("is not shown as an approval of what was merged", () => {
    const review = { people: "approved", bots: "approved", peopleEarlier: true, botsEarlier: false } as const;
    expect(peopleMark(review)).toMatchObject({ tone: "warn", word: "Approved by someone else, at an earlier commit" });
    expect(botsText(review)).toBe("A bot approved");
    expect(peopleMark({ people: "approved", bots: "none" }).tone).toBe("ok");
    expect(botsText({ ...review, botsEarlier: true })).toBe("A bot approved an earlier commit");
  });
});
