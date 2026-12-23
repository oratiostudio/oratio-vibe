import { describe, expect, it } from "vitest";
import { addPage, inFilter, landedCounts, withFiles } from "./landed";
import type { Landed, LandedRow } from "./types";

const row = (o: Partial<LandedRow> = {}): LandedRow => ({
  sha: "a", url: null, title: "t", when: 0, commits: 1, how: { kind: "pull", number: 1, base: null }, agents: [], bot: null,
  mergedBy: "same", checks: "passed", review: { people: "approved", bots: "none" }, items: [], attention: [],
  files: { state: "checked", flags: [], note: null }, ...o,
});
const unknown = row({ how: { kind: "unknown", number: null, base: null }, checks: "unknown", review: { people: "unknown", bots: "unknown" } });
const direct = row({ sha: "b", how: { kind: "direct", number: null, base: null }, checks: "none", review: { people: "none", bots: "none" } });

describe("Landed summary", () => {
  it("counts what was read and never counts unknown as good or bad", () => {
    expect(landedCounts([row(), direct, unknown], true)).toEqual({ changes: 3, straight: 1, checks: 1, noReview: 1, noItem: 3, notRead: 1 });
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
});
