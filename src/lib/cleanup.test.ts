import { describe, expect, it } from "vitest";
import { ackText, buildRequests, candidateKey, missingAcks } from "./cleanup";
import type { CleanupCandidate } from "./types";

const c = (o: Partial<CleanupCandidate>): CleanupCandidate => ({ kind: "removeWorktree", target: "/r/a", label: "worktree a", reason: "done", command: "git …", undo: null, warning: null, processAck: false, ...o });

describe("cleanup selection", () => {
  const a = c({}), b = c({ kind: "deleteGoneBranch", target: "claude/x", warning: "careful" }), d = c({ target: "/r/win", processAck: true });
  it("nothing is selected or acknowledged by default", () => {
    expect(buildRequests([a, b, d], new Set(), new Set())).toEqual([]);
  });
  it("only selected candidates become requests, with their own acknowledgement", () => {
    const sel = new Set([candidateKey(a), candidateKey(b)]);
    expect(buildRequests([a, b, d], sel, new Set([candidateKey(b), candidateKey(d)]))).toEqual([
      { kind: "removeWorktree", target: "/r/a", ack: false },
      { kind: "deleteGoneBranch", target: "claude/x", ack: true },
    ]);
  });
  it("an acknowledgement on something unselected goes nowhere", () => {
    expect(buildRequests([a], new Set([candidateKey(a)]), new Set([candidateKey(d)]))).toEqual([{ kind: "removeWorktree", target: "/r/a", ack: false }]);
  });
  it("the confirm button waits for every acknowledgement that is needed", () => {
    const sel = new Set([candidateKey(a), candidateKey(b), candidateKey(d)]);
    expect(missingAcks([a, b, d], sel, new Set()).map((x) => x.target)).toEqual(["claude/x", "/r/win"]);
    expect(missingAcks([a, b, d], sel, new Set([candidateKey(b), candidateKey(d)]))).toEqual([]);
    expect(missingAcks([a, b, d], new Set([candidateKey(a)]), new Set())).toEqual([]);
  });
  it("words the two acknowledgements", () => {
    expect(ackText(a)).toBeNull();
    expect(ackText(b)).toBe("careful");
    expect(ackText(d)).toContain("cannot check whether a program is running");
  });
});
