import { blocked, blockerOf, groupByOrg, isPrivate, needsYou, shown, visibilityOf, type OrgRow } from "./org";
import type { Project } from "./types";
import { titleOf, wtName } from "./format";
import { dueRows, todayOf } from "./planning";
import { jobsOf, jobText, unknownSessions, waitsForDecision, workRead, type Work } from "./work";

/** One row of the Home screen's "Needs you": an org row, with what the screen may say about it. */
export interface NeedRow extends OrgRow {
  /** Why it waits or what blocks it. Read from the item's text, so it is masked with the text. */
  note?: string;
  /** Shown in place of the text when it is masked, if "Private item" would be the wrong word. */
  hidden?: string;
}

export interface HomeNeeds { sessions: NeedRow[]; jobs: NeedRow[]; decisions: NeedRow[]; approvals: NeedRow[]; /** Overdue, or due within a week. */ dates: NeedRow[]; reviews: NeedRow[]; blocked: NeedRow[] }

/** How many things wait for the owner: the number in the Home heading and the sidebar. */
export const needCount = (n: HomeNeeds) => n.sessions.length + n.jobs.length + n.decisions.length + n.approvals.length + n.dates.length + n.reviews.length + n.blocked.length;

/** Every kind, in the order they are listed. */
export const NEED_KINDS: (keyof HomeNeeds)[] = ["sessions", "jobs", "decisions", "approvals", "dates", "reviews", "blocked"];

/** Only the rows that `keep` keeps, of each kind. */
export const narrowed = (n: HomeNeeds, keep: (r: NeedRow, kind: keyof HomeNeeds) => boolean): HomeNeeds =>
  Object.fromEntries(NEED_KINDS.map((k) => [k, n[k].filter((r) => keep(r, k))])) as unknown as HomeNeeds;

/** A row's text as the screen may show it. */
export function needText(r: NeedRow, review: boolean, hide: boolean): string {
  const masked = hide && r.private;
  return review && !masked ? `${r.rowId} ${r.text}` : masked && r.hidden ? r.hidden : shown(r, hide);
}

const BOT = /dependabot|renovate/i;
const OPEN_QUESTION = "cites an open question";
/** Listed under Blocked, so not repeated as something to approve. */
const MARKED_BLOCKED = "marked blocked";

const prio = (r: OrgRow) => (r.priority ? Number(r.priority[1]) : 9);
const byUrgency = (a: OrgRow, b: OrgRow) => prio(a) - prio(b) || b.blocks.length - a.blocks.length;

/**
 * What waits for the owner across every project, from what the scan and the list of sessions already read. Org by org, as in the org view,
 * so a row id is only matched inside its own org.
 */
export function homeNeeds(projects: Project[], work: Work | null = null, today: string = todayOf(new Date())): HomeNeeds {
  const out: HomeNeeds = { sessions: [], jobs: [], decisions: [], approvals: [], dates: [], reviews: [], blocked: [] };
  for (const [, group] of groupByOrg(projects)) {
    const decisionRows = new Set(group.flatMap((p) => (p.tracked ?? []).filter((t) => t.kind === "decisions").map((t) => `${p.path}\n${t.item.id}`)));
    for (const r of needsYou(group)) {
      if (r.why === MARKED_BLOCKED) continue;
      const decision = r.why === OPEN_QUESTION || decisionRows.has(`${r.path}\n${r.id}`);
      (decision ? out.decisions : out.approvals).push({ ...r, note: r.why });
    }
    for (const g of blocked(group)) out.blocked.push(...g.rows.map((r) => ({ ...r, note: blockerOf(r.text) ? `blocked by: ${g.by}` : g.by })));
  }
  const when = new Map<string, string>();
  // A row that already waits for an answer or is blocked is not listed, and counted, a second time.
  const there = new Set([...out.decisions, ...out.approvals, ...out.blocked].map((r) => `${r.path}\n${r.id}`));
  for (const p of projects) {
    for (const { item, planned, note } of dueRows(p, today).filter((r) => !there.has(`${p.path}\n${r.item.id}`))) {
      when.set(`${p.path}\n${item.id}`, planned.due!);
      out.dates.push({ project: p.name, path: p.path, private: isPrivate(p), visibility: visibilityOf(p), text: titleOf(item), rowId: item.rowId, id: item.id, file: item.file, line: item.line, blocks: [], note: planned.owner ? `${note}, owner ${planned.owner}` : note });
    }
  }
  for (const p of projects) {
    for (const pr of p.prs) {
      if (pr.isDraft || BOT.test(pr.author) || BOT.test(pr.branch)) continue;
      // The number stands in for a row id, so it stays visible when the title is masked.
      out.reviews.push({ project: p.name, path: p.path, private: isPrivate(p), visibility: visibilityOf(p), text: pr.title, rowId: `PR #${pr.number}`, file: "", line: 0, blocks: [] });
    }
  }
  const bare = { file: "", line: 0, blocks: [] };
  const where = (path: string | null, name: string) => {
    const p = projects.find((x) => x.path === path);
    return { project: p?.name ?? name, path: path ?? "", private: !p || isPrivate(p), visibility: p ? visibilityOf(p) : "unknown" as const };
  };
  const listed = work?.sessions.found;
  for (const s of listed?.list ?? []) {
    if (s.status === "waiting") out.sessions.push({ ...bare, ...where(s.path, wtName(s.path)), text: s.name || "Unnamed session", hidden: "Private session", note: s.waitingFor ?? undefined });
  }
  for (let k = 0; k < (listed?.elsewhere.waiting ?? 0); k++) out.sessions.push({ ...bare, project: "", path: "", private: false, visibility: "unknown", text: "A session outside these projects" });
  for (const j of jobsOf(work)) if (waitsForDecision(j)) out.jobs.push({ ...bare, ...where(j.path, j.repository), text: jobText(j), hidden: jobText(j) });
  out.decisions.sort(byUrgency);
  out.approvals.sort(byUrgency);
  const dueOf = (r: NeedRow) => when.get(`${r.path}\n${r.id}`) ?? "";
  out.dates.sort((a, b) => dueOf(a).localeCompare(dueOf(b)));
  out.blocked.sort(byUrgency);
  return out;
}

/** Projects whose pull requests were asked for and could not be read, so an empty list does not mean none. */
export const unreadPulls = (projects: Project[]): number => projects.filter((p) => p.gh === "no-gh" || p.gh.startsWith("error")).length;

/** Checkouts whose pull requests GitHub was not asked for yet: it said to wait, or reading was paused. */
export const waitingPulls = (projects: Project[]): number => projects.filter((p) => p.gh === "unread").length;

/** Whether "nothing needs you" may be said: everything that could hold something was read. */
export function allRead(o: {
  projects: Project[]; scanning: boolean; /** Folders without an answer: being read, failed now or earlier, or left out of what was read. */ missing: number;
  useGh: boolean; paused: boolean; remote: boolean; work: Work | null; desktop: boolean; paths?: Set<string>;
}): boolean {
  return !o.scanning && !o.missing && o.useGh && !o.paused && !o.remote && !o.projects.some((p) => p.remoteOnly)
    && !unreadPulls(o.projects) && !waitingPulls(o.projects) && !unaskedPulls(o.projects) && (!o.desktop || (workRead(o.work) && !unknownSessions(o.work, o.paths)));
}

/** Checkouts scanned while "GitHub PRs" was off: nothing was asked until the next scan. A folder without git is never asked. */
export const unaskedPulls = (projects: Project[]): number => projects.filter((p) => p.git && p.gh === "off").length;
