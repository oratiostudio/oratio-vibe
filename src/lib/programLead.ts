// The program lead: an AI that writes a note from the briefing's facts. Here: its settings, what its text is asked for, and its runs.
// The text itself is made in `program_lead.rs`, which leaves out every project that is not turned on.
import { askedFor, stuck, stuckGaps } from "./briefing";
import { isPrivate } from "./org";
import type { Project } from "./types";
import type { Note } from "./watch";
import type { Work } from "./work";

export type LeadModel = "haiku" | "sonnet" | "opus";
export const LEAD_MODELS: { id: LeadModel; label: string }[] = [
  { id: "haiku", label: "Haiku (cheapest)" }, { id: "sonnet", label: "Sonnet" }, { id: "opus", label: "Opus (most expensive)" },
];
export interface Lead { on: boolean; model: LeadModel; projects: string[]; /** The settings could not be read, so everything is off. */ damaged: boolean }
export const LEAD_OFF: Lead = { on: false, model: "sonnet", projects: [], damaged: false };
export type LeadChange = { set: "on"; to: boolean } | { set: "model"; to: LeadModel } | { set: "project"; to: { path: string; on: boolean } };
export interface LeadShown { path: string; name: string; head: string | null; online: boolean; stuck: string[] }
export interface LeadAsked { days: number; projects: LeadShown[]; gaps: string[] }
export interface LeadPreview { /** Which text this is: only the last one that was shown can be sent. */ id: number; text: string; projects: string[] }
export interface LeadNote { text: string; /** In seconds. */ at: number; model: LeadModel; days: number; projects: string[] }
export interface LeadStatus { note: LeadNote | null; running: boolean; /** Why the last run gave no note. */ failed: string | null; left: number; /** When a run is free again, in seconds. */ next: number | null }
export const LEAD_RUNS = 5;
export const NO_STATUS: LeadStatus = { note: null, running: false, failed: null, left: 0, next: null };

export const modelName = (m: LeadModel): string => m[0].toUpperCase() + m.slice(1);

/** "3 of 5 runs left." */
export function leftText(s: LeadStatus): string {
  if (s.left > 0) return `${s.left} of ${LEAD_RUNS} runs left in 24 hours.`;
  const at = s.next === null ? "" : ` The next one is free ${new Date(s.next * 1000).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" })}.`;
  return `All ${LEAD_RUNS} runs of the last 24 hours are used.${at}`;
}

/** Why the text cannot be sent now. "" when it can. */
export function noSend(s: LeadStatus, preview: LeadPreview | null, hidden: boolean, desktop: boolean): string {
  if (!desktop) return "Writing a note needs the desktop app.";
  if (s.running) return "A note is being written.";
  if (hidden) return "Turn off \"Hide private\" to see the text before you send it.";
  if (s.left < 1) return leftText(s);
  return preview ? "" : "There is no text to send yet.";
}

/** The projects of `list` that the owner turned on. */
export const chosenOf = (list: Project[], lead: Lead): Project[] => (lead.on ? list.filter((p) => lead.projects.includes(p.path)) : []);

const count = (n: number) => `${n} ${n === 1 ? "project" : "projects"}`;

/** "On for 2 projects, with Sonnet." */
export function leadText(lead: Lead, here: number, within?: string): string {
  if (lead.damaged) return "⚠ Its settings could not be read, so it is off. The next change you make starts again from off.";
  if (!lead.on) return "Off.";
  if (!lead.projects.length) return "On, but no project is chosen yet.";
  return `On for ${count(lead.projects.length)}, with ${modelName(lead.model)}.${here < lead.projects.length ? ` ${here || "None"} of them ${here === 1 ? "is" : "are"} shown here${within ? ` in ${within}` : ""}.` : ""}`;
}

/** A text that was made has facts of a private project. One that is no longer found counts as private. */
export const holdsPrivate = (made: { projects: string[] } | null, all: Project[]): boolean =>
  !!made?.projects.some((path) => { const p = all.find((x) => x.path === path); return !p || isPrivate(p); });

export const visibilityWord = (p: Project): string => (isPrivate(p) ? "private or not known to be public" : "public");

/** What the preview is asked for: only the chosen projects, with the rows "What is stuck" shows for them. */
export function leadAsk(chosen: Project[], notes: Record<string, Note>, work: Work | null, useGh: boolean, desktop: boolean, landed: Record<string, number | null | undefined>, days: number, now: number, /** Turned on, and not among `chosen`. */ absent = 0): LeadAsked {
  const heads = new Map(askedFor(chosen, notes, now).map((a) => [a.path, a.head]));
  const rows = stuck(chosen, notes, work, false, now, landed);
  return {
    days,
    projects: chosen.map((p) => ({
      path: p.path, name: p.name, head: heads.get(p.path) ?? null, online: heads.has(p.path),
      stuck: rows.filter((r) => r.path === p.path).map((r) => `${r.label}: ${r.text}`),
    })),
    gaps: [
      ...(absent > 0 ? [`${absent} more ${absent === 1 ? "project is" : "projects are"} turned on and not in this: not shown on Home now, or not read.`] : []),
      ...stuckGaps(chosen, notes, work, useGh, desktop),
    ],
  };
}
