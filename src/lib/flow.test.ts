import { describe, expect, it } from "vitest";
import { flowCode, label, selFromNode, selNodeId } from "./flow";
import type { Project } from "./types";
import type { Palette } from "./mermaid";

const pal = new Proxy({}, { get: () => "#123456" }) as unknown as Palette;

const proj = {
  name: "demo", percent: 40, path: "/x", counts: { done: 1, partial: 1, todo: 1, blocked: 1 },
  items: [
    { id: "i0", text: "Done thing", state: "done", kind: "checkbox", file: "R.md", line: 1, section: "", refs: [], tag: null },
    { id: "i1", text: 'Build "sync" <engine> PR #7', state: "partial", kind: "checkbox", file: "R.md", line: 2, section: "", refs: [7], tag: null },
    { id: "i2", text: "Next thing", state: "todo", kind: "checkbox", file: "R.md", line: 3, section: "", refs: [], tag: null },
    { id: "i3", text: "Stuck", state: "blocked", kind: "checkbox", file: "R.md", line: 4, section: "", refs: [], tag: null },
  ],
  prs: [{ number: 7, title: "Sync engine", branch: "feat/sync", isDraft: false, url: "u", updatedAt: "", author: "a" }],
  branches: [
    { name: "main", isDefault: true, current: false, ahead: 0, behind: 0, lastCommitTs: 0, lastSubject: "", status: "default", pr: null, worktree: null },
    { name: "feat/sync", isDefault: false, current: true, ahead: 2, behind: 0, lastCommitTs: 0, lastSubject: "", status: "active", pr: 7, worktree: null },
  ],
} as unknown as Project;

describe("flow", () => {
  it("wraps and sanitises labels", () => {
    const l = label('say "hi" <b>');
    expect(l).not.toContain('"');
    expect(l).not.toContain("<b>");
    expect(label("PR #12")).toBe("PR #35;12"); // Mermaid entity, so the hash survives
    expect(label("a ".repeat(60), 10, 2).split("<br/>").length).toBe(2);
  });

  it("builds lanes, item links and a branch to PR chain", () => {
    const c = flowCode(proj, pal, null);
    expect(c.startsWith("flowchart LR")).toBe(true);
    for (const l of ["lane_partial", "lane_todo", "lane_blocked", "lane_done", "item_i1", "br_1", "pr_7"]) expect(c).toContain(l);
    expect(c).toContain("item_i1 -.-> pr_7");
    expect(c).toContain("br_1 --> pr_7");
    expect(c).not.toContain("br_0"); // default branch is not drawn
  });

  it("round-trips node ids and highlights the selection", () => {
    expect(selFromNode("item_i1", proj)).toEqual({ t: "item", id: "i1" });
    expect(selFromNode("br_1", proj)).toEqual({ t: "branch", name: "feat/sync" });
    expect(selFromNode("pr_7", proj)).toEqual({ t: "pr", n: 7 });
    expect(selFromNode("lane_git", proj)).toEqual({ t: "lane", s: "git" });
    const sel = { t: "item", id: "i1" } as const;
    expect(selNodeId(sel, proj)).toBe("item_i1");
    expect(flowCode(proj, pal, sel)).toMatch(/item_i1\[.*\]:::now,sel/);
  });
});
