import { describe, expect, it } from "vitest";
import { groupOf, GROUPS, keepViews, showGroup, shownGroups, showView, START, VIEW_LABELS, type Kept, type ViewId } from "./projectTabs";

describe("project tabs", () => {
  it("reaches every view exactly once", () => {
    const listed = shownGroups().flatMap((g) => g.views);
    expect([...listed].sort()).toEqual((Object.keys(VIEW_LABELS) as ViewId[]).sort());
    expect(new Set(listed).size).toBe(listed.length);
    for (const v of listed) expect(groupOf(v).views).toContain(v);
  });
  it("shows Plan, Activity, Safety, Cost and Advanced, and never a tab without a view", () => {
    expect(shownGroups().map((g) => g.label)).toEqual(["Plan", "Activity", "Safety", "Cost", "Advanced"]);
    const empty = GROUPS.map((g) => (g.id === "safety" ? { ...g, views: [] } : g));
    expect(shownGroups(empty).map((g) => g.label)).toEqual(["Plan", "Activity", "Cost", "Advanced"]);
  });
  it("starts on the board", () => {
    expect(START.view).toBe("board");
  });
  it("opens a group on its first view, then on the one it showed last", () => {
    let s = showGroup(START, "advanced");
    expect(s.view).toBe("toolchain");
    s = showView(s, "worktrees");
    s = showGroup(s, "activity");
    expect(s.view).toBe("landed");
    s = showView(s, "timeline");
    s = showGroup(s, "plan");
    expect(s.view).toBe("board");
    expect(showGroup(s, "advanced").view).toBe("worktrees");
    expect(showGroup(s, "activity").view).toBe("timeline");
  });
  it("remembers the view a jump left behind, and ignores the open group", () => {
    const s = showView(showView(START, "run"), "cost");
    expect(showGroup(s, "plan").view).toBe("run");
    expect(showGroup(s, "cost")).toBe(s);
    expect(showGroup(s, "safety").view).toBe("ready");
  });
});

describe("views kept mounted", () => {
  const stamps = (gh: boolean) => (v: ViewId) => (v === "landed" ? String(gh) : "");
  it("keeps only the views with something to lose, and only once shown", () => {
    let k: Kept = keepViews({}, "board", stamps(true));
    expect(k).toEqual({});
    for (const v of ["run", "toolchain", "landed", "timeline", "spot", "cost", "worktrees"] as ViewId[]) k = keepViews(k, v, stamps(true));
    expect(Object.keys(k).sort()).toEqual(["cost", "landed", "run", "spot"]);
  });
  it("drops hidden Landed when GitHub reading is switched, so it is not read off screen", () => {
    let k = keepViews({}, "landed", stamps(true));
    k = keepViews(k, "board", stamps(false));
    expect(k.landed).toBeUndefined();
    expect(keepViews(k, "board", stamps(true)).landed).toBeUndefined();
    expect(keepViews({ landed: "true" }, "landed", stamps(false)).landed).toBe("false");
  });
});
