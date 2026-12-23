// One project's line on Program: how many pieces of work stand on each step, and which projects of the group it depends on.
import { githubNotes, STEPS, type Graph } from "./graph";
import { isPrivate } from "./org";
import type { LinkReport, Project } from "./types";
import type { Note } from "./watch";
import type { Work } from "./work";

type StepId = (typeof STEPS)[number]["id"];

export interface Strip {
  /** Null: something that feeds this count was not read. */
  counts: Record<StepId, number | null>;
  /** Pieces that stand on no step. */
  nowhere: number | null;
  /** What is off, was not read or could not be read again. */
  notes: string[];
}

/** The counts of the project's own graph. One that a missing source could change is not known, and never 0. */
export function stripOf(p: Project, graph: Graph | undefined, note: Note | undefined, work: Work | null, masked: boolean): Strip {
  const local = !p.git || p.gh === "no-remote";
  const read = !note?.error;
  const github = read && (local || (p.gh === "ok" && !!note?.github?.whole && !note.githubError));
  const sessions = !!work && work.sessions.readAt !== null && !work.sessions.error;
  // a job can stand on any step
  const jobs = !!work && work.runner.readAt !== null && !work.runner.error;
  // a piece stands on the furthest step a source gives it, so one unread source can empty the steps before it
  const later = github && jobs, all = later && sessions;
  const known: Record<StepId, boolean> = { approve: all, build: all, checks: later, review: later, merge: later };
  const at = (id: string | null) => graph!.pieces.filter((x) => x.place === id).length;
  const failed = (what: string, r: { error: string | null } | undefined) => (r?.error ? [`⚠ ${what} could not be read.`] : []);
  return {
    counts: Object.fromEntries(STEPS.map((s) => [s.id, graph && known[s.id] ? at(s.id) : null])) as Strip["counts"],
    nowhere: graph && all ? at("pullOpen") + at(null) : null,
    notes: [
      ...(note?.error ? ["⚠ This project could not be read again."] : []),
      ...(local ? [] : p.gh === "ok" && note?.githubError ? ["⚠ GitHub could not be read again."] : githubNotes(p, note, masked)),
      ...(work && (work.sessions.readAt !== null || work.sessions.error) && (work.runner.readAt !== null || work.runner.error) ? [] : ["Sessions and runner jobs are not read yet."]),
      ...failed("Claude Code sessions", work?.sessions), ...failed("The lead runner's jobs", work?.runner),
      ...(work?.runner.found?.truncated ? ["The runner left out older jobs."] : []),
    ],
  };
}

export interface Dependency { path: string; how: "declared" | "worked out from its task list" }

/** The projects of `group` that this one depends on. A citation alone is not a dependency. */
export function dependsOn(links: LinkReport, path: string, group: string[]): Dependency[] {
  const found = new Map<string, Dependency["how"]>();
  for (const l of links.links) {
    if (l.fromPath !== path || !l.toPath || l.toPath === path || !group.includes(l.toPath)) continue;
    if (!l.inferred && l.type === "depends-on") found.set(l.toPath, "declared");
    else if (l.inferred && !found.has(l.toPath) && l.evidence.some((e) => e.note.startsWith("depends on "))) found.set(l.toPath, "worked out from its task list");
  }
  return [...found].map(([to, how]) => ({ path: to, how }));
}

/** A project that is not in this scan counts as private. */
export const projectName = (p: Project | undefined, hidePrivate: boolean): string => (p && !(hidePrivate && isPrivate(p)) ? p.name : "Private project");
