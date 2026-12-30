import { describe, expect, it } from "vitest";
import { groupOf, GROUPS, keepViews, LEVELS, pageOf, rowsOf, switchOf, showGroup, shownGroups, showView, START, VIEW_LABELS, type Kept, type ViewId } from "./projectTabs";

describe("project tabs", () => {
  it("reaches every view exactly once", () => {
    const listed = shownGroups().flatMap((g) => g.views);
    expect([...listed].sort()).toEqual((Object.keys(VIEW_LABELS) as ViewId[]).sort());
    expect(new Set(listed).size).toBe(listed.length);
    for (const v of listed) expect(groupOf(v).views).toContain(v);
  });
  it("shows Work, Define, Check, Activity, Safety, Cost and Advanced, and never a tab without a view", () => {
    expect(shownGroups().map((g) => g.label)).toEqual(["Work", "Define", "Check", "Activity", "Safety", "Cost", "Advanced"]);
    const empty = GROUPS.map((g) => (g.id === "safety" ? { ...g, views: [] } : g));
    expect(shownGroups(empty).map((g) => g.label)).toEqual(["Work", "Define", "Check", "Activity", "Cost", "Advanced"]);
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
    s = showGroup(s, "work");
    expect(s.view).toBe("board");
    expect(showGroup(s, "advanced").view).toBe("worktrees");
    expect(showGroup(s, "activity").view).toBe("timeline");
  });
  it("remembers the view a jump left behind, and ignores the open group", () => {
    const s = showView(showView(START, "run"), "cost");
    expect(showGroup(s, "work").view).toBe("run");
    expect(showGroup(s, "cost")).toBe(s);
    expect(showGroup(s, "safety").view).toBe("spot");
  });
  it("marks every page under Define and Check, the required ones first, and no other page", () => {
    const rows = (id: string) => rowsOf(GROUPS.find((g) => g.id === id)!.views).map((r) => [r.level, r.views]);
    expect(rows("define")).toEqual([["required", ["ready", "brief", "goals"]], ["recommended", ["discovery", "quality", "log"]], ["optional", ["design"]]]);
    expect(rows("check")).toEqual([["optional", ["try", "feedback", "release", "operate", "lookback"]]]);
    const marked = GROUPS.filter((g) => g.id === "define" || g.id === "check").flatMap((g) => g.views);
    expect(Object.keys(LEVELS).sort()).toEqual([...marked].sort());
  });
  it("reaches Graph inside Board and Milestones inside Priorities", () => {
    const work = GROUPS.find((g) => g.id === "work")!.views;
    expect(rowsOf(work)).toEqual([{ level: undefined, views: ["board", "run", "priorities"] }]);
    expect(switchOf("board", work).map((x) => x.label)).toEqual(["Columns", "Graph"]);
    expect(switchOf("milestones", work).map((x) => x.view)).toEqual(["priorities", "milestones"]);
    expect(switchOf("priorities", work.filter((v) => v !== "milestones"))).toEqual([]);
    expect(switchOf("run", work)).toEqual([]);
    expect([pageOf("graph"), pageOf("milestones"), pageOf("run")]).toEqual(["board", "priorities", "run"]);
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
