import { describe, expect, it } from "vitest";
import { worktreeLine, wtName } from "./format";
import type { WorktreeInfo } from "./types";

const w = (o: Partial<WorktreeInfo>): WorktreeInfo => ({ path: "/r/wt-a", branch: "claude/x", isMain: false, status: "SAFE", reasons: [], owner: "agent", dirty: 0, ahead: 0, behind: 0, lastCommitTs: 1000, missing: false, ignoredFiles: [], live: null, pr: null, prState: null, items: [], ledgerRow: null, ...o });
const NOW = 1000 + 9 * 86400;

describe("worktree helpers", () => {
  it("names a worktree by its folder", () => {
    expect(wtName("/r/wt-a")).toBe("wt-a");
    expect(wtName("C:\\r\\wt-a\\")).toBe("wt-a");
  });
  it("says an agent is live when a known agent program runs there", () => {
    expect(worktreeLine(w({ live: ["node", "claude"] }), NOW)).toBe("in worktree wt-a, agent live");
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
