import { describe, expect, it } from "vitest";
import { buildApproval, changedSince, ledgerBehind, moveId, resumePrompt, topN } from "./run";
import type { Project, RunRecord } from "./types";

const it_ = (id: string, text: string, hash: string, file = "R.md", line = 1) => ({ id, text, hash, file, line, section: "S", state: "todo", kind: "checkbox", refs: [], tag: null });
const proj = {
  items: [it_("i0", "One", "h0"), it_("i1", "Two", "h1"), it_("i2", "Held", "h2"), it_("i3", "Three", "h3")],
  queue: { ready: [{ id: "i0", hash: "h0" }, { id: "i1", hash: "h1" }, { id: "i3", hash: "h3" }], onHold: [{ id: "i2", reason: "marked blocked" }] },
} as unknown as Project;

describe("run helpers", () => {
  it("moves an id one step and stops at the ends", () => {
    expect(moveId(["a", "b", "c"], "b", -1)).toEqual(["b", "a", "c"]);
    expect(moveId(["a", "b", "c"], "c", 1)).toEqual(["a", "b", "c"]);
    expect(moveId(["a", "b", "c"], "a", -1)).toEqual(["a", "b", "c"]);
    expect(moveId(["a"], "zzz", 1)).toEqual(["a"]);
  });

  it("takes the top n", () => {
    expect(topN(["a", "b", "c"], 2)).toEqual(["a", "b"]);
    expect(topN(["a", "b"], 9)).toEqual(["a", "b"]);
    expect(topN(["a", "b"], -3)).toEqual([]);
  });

  it("builds an approval in the owner's order with the held items beside it", () => {
    const a = buildApproval(proj, ["i3", "i0", "i1"], new Set(["i3", "i1"]));
    expect(a.items.map((i) => i.id)).toEqual(["i3", "i1"]);
    expect(a.items[0]).toEqual({ id: "i3", text: "Three", hash: "h3", file: "R.md", line: 1, section: "S" });
    expect(a.onHold).toEqual([{ id: "i2", text: "Held", reason: "marked blocked" }]);
  });

  it("notices a row that changed since approval even when ids moved", () => {
    const rec = { items: [{ id: "i9", text: "One", hash: "h0", file: "R.md", line: 1, section: "" }, { id: "i8", text: "Old", hash: "zz", file: "R.md", line: 2, section: "" }] } as unknown as RunRecord;
    expect(changedSince(proj, rec).map((i) => i.text)).toEqual(["Old"]);
  });

  it("flags a ledger that is behind its pull request", () => {
    expect(ledgerBehind("inReview", "merged")).toMatch(/merged/);
    expect(ledgerBehind("merged", "merged")).toBeNull();
    expect(ledgerBehind("building", "closed")).toMatch(/closed/);
    expect(ledgerBehind("parked", "closed")).toBeNull();
    expect(ledgerBehind("inReview", "open")).toBeNull();
    expect(ledgerBehind("inReview", null)).toBeNull();
  });

  it("writes a resume prompt", () => {
    expect(resumePrompt("prompts/dev-lead.md", "build-log/A_RUN.md")).toContain("`prompts/dev-lead.md`");
    expect(resumePrompt(null, "L.md")).toContain("`L.md`");
  });
});
