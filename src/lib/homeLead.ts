// What the program lead panel says without AI: a few facts that no chart on Home shows, and what to start with.
import { agoText } from "./cache";
import { IDLE_DAYS, lastWork, PERIODS, type Moved, type Stuck } from "./briefing";
import type { HomeNeeds, NeedRow } from "./needs";
import { needText } from "./needs";
import { tally } from "./org";
import { plural } from "./timeline";
import type { Project } from "./types";

export interface Start { path: string; project: string; id?: string; text: string; why: string }

const START = 3;

/** What to begin with: agents that stand still because of the owner, then what is broken, then what holds up other work, then the rest in its order. Blocked work waits for something else, so it is never here. */
export function startWith(needs: HomeNeeds, stuck: Stuck[], hide: boolean): Start[] {
  const of = (r: NeedRow, why: string, review = false): Start => ({ path: r.path, project: hide && r.private && !r.path ? "Private repository" : r.project, id: r.id, text: needText(r, review, hide), why });
  const asked = [...needs.decisions, ...needs.approvals];
  const urgent = (r: NeedRow) => r.priority === "P0" || r.priority === "P1";
  const reason = (r: NeedRow) => [r.priority && `Priority ${r.priority}`, r.blocks.length > 0 && `Holds up ${plural(r.blocks.length, "other item")}`].filter(Boolean).join(", ");
  const first = asked.filter((r) => urgent(r) || r.blocks.length > 0).sort((a, b) => Number(urgent(b)) - Number(urgent(a)) || b.blocks.length - a.blocks.length);
  return [
    ...needs.sessions.map((r) => of(r, "An agent is waiting for you")),
    ...needs.jobs.map((r) => of(r, "The runner needs your decision")),
    ...stuck.filter((s) => s.kind === "checks" && s.branch).map((s): Start => ({ path: s.path ?? "", project: s.project, text: "The checks fail on the default branch", why: "New work builds on it" })),
    ...first.map((r) => of(r, reason(r))),
    ...needs.reviews.map((r) => of(r, "Ready for your review", true)),
    ...asked.filter((r) => !first.includes(r)).map((r) => of(r, needs.decisions.includes(r) ? "Open decision" : "Approval or action from you")),
  ].slice(0, START);
}

/** Facts across the projects on Home. Each is left out when it is not known. */
export function leadFacts(o: { projects: Project[]; needs: HomeNeeds; moved: Moved[]; /** Every record was read, for the whole period. */ movedRead: boolean; days: number; landed: Record<string, number | null | undefined>; now: number }): string[] {
  const { projects, moved, now } = o;
  const name = (path: string) => projects.find((p) => p.path === path)?.name;
  const out: string[] = [];
  const t = tally(projects);
  if (t.percent !== null) out.push(`${t.percent}% of the listed work is done, across ${plural(projects.length, "project")}.`);
  if (projects.length > 1 && o.movedRead) {
    const total = moved.reduce((n, m) => n + m.total, 0);
    const most = [...moved].sort((a, b) => b.total - a.total)[0];
    const period = PERIODS.find((p) => p.days === o.days)!.label.toLowerCase();
    if (total && most.total * 2 > total && name(most.path)) out.push(`Most of what landed in the ${period} is in ${name(most.path)}: ${most.total} of ${total}.`);
  }
  const flagged = moved.reduce((n, m) => n + m.flagged, 0);
  if (flagged) out.push(`${plural(flagged, "landed change")} ${flagged === 1 ? "needs" : "need"} a look from you, under Spot checks in ${flagged === 1 ? "its project" : "their projects"}.`);
  const quiet = projects
    .filter((p) => p.counts.partial + p.counts.todo > 0)
    .map((p) => ({ p, at: lastWork(p, o.landed[p.path]) }))
    .filter((x) => x.at > 0 && now / 1000 - x.at >= IDLE_DAYS * 86_400)
    .sort((a, b) => a.at - b.at);
  if (quiet.length) out.push(`${quiet[0].p.name} has open work, and nothing was seen there since ${agoText(quiet[0].at * 1000, now).replace(/^updated /, "")}.${quiet.length > 1 ? ` ${plural(quiet.length - 1, "more project")} ${quiet.length === 2 ? "is" : "are"} as quiet.` : ""}`);
  return out;
}
