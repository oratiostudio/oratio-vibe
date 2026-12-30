// The project page's tabs: which views each group holds, what each group last showed, and which views stay mounted.

export const VIEW_LABELS = {
  board: "Board", graph: "Graph", run: "Hand to agent", discovery: "Discovery", brief: "Brief", goals: "Goals", feedback: "Feedback", priorities: "Priorities", design: "Design review", quality: "Quality bar", try: "Try it", milestones: "Milestones", release: "Release", operate: "Operate", lookback: "Look back", log: "Decisions and risks",
  landed: "Landed", timeline: "Timeline",
  ready: "Readiness", spot: "Spot checks", guardrails: "Guardrails",
  cost: "Cost",
  toolchain: "Toolchain", git: "Branches & PRs", worktrees: "Worktrees", code: "Code TODOs",
} as const;
export type ViewId = keyof typeof VIEW_LABELS;
export type GroupId = "work" | "define" | "check" | "activity" | "safety" | "cost" | "advanced";
export interface Group { id: GroupId; label: string; views: readonly ViewId[] }

/** In the order shown. A group with no views is not drawn. */
export const GROUPS: readonly Group[] = [
  { id: "work", label: "Work", views: ["board", "graph", "run", "priorities", "milestones"] },
  // Define lists its views by level, the required ones first
  { id: "define", label: "Define", views: ["ready", "brief", "goals", "discovery", "quality", "log", "design"] },
  { id: "check", label: "Check", views: ["try", "feedback", "release", "operate", "lookback"] },
  { id: "activity", label: "Activity", views: ["landed", "timeline"] },
  { id: "safety", label: "Safety", views: ["spot", "guardrails"] },
  { id: "cost", label: "Cost", views: ["cost"] },
  { id: "advanced", label: "Advanced", views: ["toolchain", "git", "worktrees", "code"] },
];

/** How much a page under Define or Check asks to be filled in (docs/specs/project-setup.md). The others carry no level. */
export type Level = "required" | "recommended" | "optional";
export const LEVEL_LABELS: Record<Level, string> = { required: "Required", recommended: "Recommended", optional: "Optional" };
export const LEVELS: Partial<Record<ViewId, Level>> = {
  ready: "required", brief: "required", goals: "required",
  discovery: "recommended", quality: "recommended", log: "recommended",
  design: "optional", try: "optional", feedback: "optional", release: "optional", operate: "optional", lookback: "optional",
};

/** Two views that are one page, switched inside it: the second has no button of its own. */
export const INSIDE: Partial<Record<ViewId, ViewId>> = { graph: "board", milestones: "priorities" };
const SWITCH_LABELS: Partial<Record<ViewId, string>> = { board: "Columns", priorities: "By priority" };
/** The button a view is under. */
export const pageOf = (v: ViewId): ViewId => INSIDE[v] ?? v;
/** The switch inside a page, for those of its views on offer. Empty when there is nothing to switch between. */
export const switchOf = (view: ViewId, offered: readonly ViewId[]): { view: ViewId; label: string }[] => {
  const page = offered.filter((v) => pageOf(v) === pageOf(view));
  return page.length > 1 ? page.map((v) => ({ view: v, label: SWITCH_LABELS[v] ?? VIEW_LABELS[v] })) : [];
};
/** A group's buttons, in rows of one level each. */
export const rowsOf = (offered: readonly ViewId[]): { level?: Level; views: ViewId[] }[] => {
  const rows: { level?: Level; views: ViewId[] }[] = [];
  for (const v of offered.filter((x) => !INSIDE[x])) {
    const last = rows[rows.length - 1];
    if (last && last.level === LEVELS[v]) last.views.push(v);
    else rows.push({ level: LEVELS[v], views: [v] });
  }
  return rows;
};

export const shownGroups = (groups: readonly Group[] = GROUPS): Group[] => groups.filter((g) => g.views.length > 0);
/** The views to offer: goals and milestones only where a project has some. */
export const viewsOf = (g: Group, goals: boolean, planned = false): ViewId[] => g.views.filter((v) => (v !== "goals" || goals) && (v !== "milestones" || planned));
export const groupOf = (view: ViewId): Group => GROUPS.find((g) => g.views.includes(view))!;

/** The view on screen, and the one each group showed last. Lives as long as the project page. */
export interface TabState { view: ViewId; last: Partial<Record<GroupId, ViewId>> }

export const START: TabState = { view: "board", last: {} };
export const showView = (s: TabState, view: ViewId): TabState => ({ view, last: { ...s.last, [groupOf(s.view).id]: s.view, [groupOf(view).id]: view } });
/** A group opens on what it showed last, or on its first view. */
export const showGroup = (s: TabState, id: GroupId): TabState => {
  const g = GROUPS.find((x) => x.id === id)!;
  if (!g.views.length || g.views.includes(s.view)) return s;
  return showView(s, s.last[id] ?? g.views[0]);
};

/** Views that stay mounted, hidden, once shown, so what was typed or loaded is still there on return. */
export const KEPT_VIEWS: readonly ViewId[] = ["run", "cost", "landed", "spot"];

export type Kept = Partial<Record<ViewId, string>>;
/**
 * The views to keep after showing `view`. A view's stamp names what it was read with: when that changes while the view
 * is hidden it is dropped, so it reads again only when next shown.
 */
export function keepViews(kept: Kept, view: ViewId, stamp: (v: ViewId) => string): Kept {
  const next: Kept = {};
  for (const v of KEPT_VIEWS) if (v === view || kept[v] === stamp(v)) next[v] = stamp(v);
  return next;
}
