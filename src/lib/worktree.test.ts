import { describe, expect, it } from "vitest";
import { verdictOf, verdictText, worktreeLine, wtName } from "./format";
import type { WorktreeInfo } from "./types";

const w = (o: Partial<WorktreeInfo>): WorktreeInfo => ({ path: "/r/wt-a", branch: "claude/x", isMain: false, status: "SAFE", reasons: [], owner: "agent", dirty: 0, ahead: 0, behind: 0, lastCommitTs: 1000, missing: false, ignoredFiles: [], live: null, pr: null, prState: null, items: [], ledgerRow: null, evidence: null, ...o });
const NOW = 1000 + 9 * 86400;

describe("worktree helpers", () => {
  it("names a worktree by its folder", () => {
    expect(wtName("/r/wt-a")).toBe("wt-a");
    expect(wtName("C:\\r\\wt-a\\")).toBe("wt-a");
  });
  it("says an agent is live when a known agent program runs there", () => {
    expect(worktreeLine(w({ live: ["node", "claude"] }), NOW)).toBe("in worktree wt-a, agent live");
  });
  it("knows grok and agy by their whole name only", () => {
    for (const name of ["grok", "agy", "Grok.exe", "grok-native", "grok-1.0.116"]) expect(worktreeLine(w({ live: [name] }), NOW)).toBe("in worktree wt-a, agent live");
    for (const name of ["ngrok", "grokker", "agy.sh", "grok-2", "grok-notes.sh"]) expect(worktreeLine(w({ live: [name] }), NOW)).toBe("in worktree wt-a, idle 9 days");
  });
  it("does not call a worktree live when the check did not run or found only a shell", () => {
    expect(worktreeLine(w({ live: null }), NOW)).toBe("in worktree wt-a, idle 9 days");
    expect(worktreeLine(w({ live: ["zsh"] }), NOW)).toBe("in worktree wt-a, idle 9 days");
  });
  it("adds uncommitted counts and handles today and a missing folder", () => {
    expect(worktreeLine(w({ dirty: 3 }), NOW)).toBe("in worktree wt-a, idle 9 days, 3 uncommitted");
    expect(worktreeLine(w({ lastCommitTs: NOW - 60 }), NOW)).toBe("in worktree wt-a, active today");
    expect(worktreeLine(w({ missing: true }), NOW)).toBe("in worktree wt-a, folder missing");
  });
});

describe("evidence verdicts", () => {
  it("words each verdict and reads an unrecognised one as undecided", () => {
    expect(verdictText("superseded")).toBe("already on the default branch");
    expect(verdictText("unique-work")).toBe("holds work found nowhere else");
    expect(verdictText("something-newer")).toBe("could not be decided");
    expect(verdictOf("superseded-but-dirty").tone).toBe("warn");
    expect(verdictOf("unique-work").tone).toBe("bad");
  });
});
