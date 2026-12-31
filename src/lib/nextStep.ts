// The "Next step" line on a project page (UX3): answer the questions, close the gaps, add items, hand to agent. It names the first one still open.
import { hideAnswers, missingText } from "./readiness";
import { unansweredText } from "./survey";
import type { Project } from "./types";

export interface NextStep {
  kind: "questions" | "gaps" | "items" | "hand";
  text: string;
  /** Absent where there is nothing to press: the questions of a private project under Hide private. */
  button?: string;
}

/** The ready items, and how many of them an agent was already given: ready says only that nothing holds them. */
const hand = (p: Project, sent?: ReadonlyMap<string, unknown>): string => {
  const again = sent ? p.queue.ready.filter((r) => sent.has(r.id)).length : 0;
  return `${p.queue.ready.length} ready to hand to an agent${again ? `, ${again} of them already in an earlier hand-over` : ""}`;
};

/** Null when no step is open, also with work that is all on hold, and for a repository that is not checked out. */
export function nextStep(p: Project, masked: boolean, sent?: ReadonlyMap<string, unknown>): NextStep | null {
  if (p.remoteOnly) return null;
  if (p.unanswered) return { kind: "questions", text: unansweredText(p.unanswered, masked), button: masked ? undefined : "Answer the next one" };
  const missing = missingText(masked ? hideAnswers(p.readiness ?? []) : p.readiness);
  if (missing) return { kind: "gaps", text: missing, button: "Close the gaps" };
  if (!p.counts.partial && !p.counts.todo && !p.counts.blocked) return { kind: "items", text: "No open work items", button: "Add items" };
  if (p.queue.ready.length) return { kind: "hand", text: hand(p, sent), button: "Hand to agent" };
  return null;
}

/** What is ready to hand over while an earlier step is open, so that it stays in sight. */
export const alsoReady = (p: Project, step: NextStep | null, sent?: ReadonlyMap<string, unknown>): string => (step && step.kind !== "hand" && p.queue.ready.length ? hand(p, sent) : "");
