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

const hand = (p: Project): string => `${p.queue.ready.length} ready to hand to an agent`;

/** Null when no step is open, also with work that is all on hold, and for a repository that is not checked out. */
export function nextStep(p: Project, masked: boolean): NextStep | null {
  if (p.remoteOnly) return null;
  if (p.unanswered) return { kind: "questions", text: unansweredText(p.unanswered, masked), button: masked ? undefined : "Answer the next one" };
  const missing = missingText(masked ? hideAnswers(p.readiness ?? []) : p.readiness);
  if (missing) return { kind: "gaps", text: missing, button: "Close the gaps" };
  if (!p.counts.partial && !p.counts.todo && !p.counts.blocked) return { kind: "items", text: "No open work items", button: "Add items" };
  if (p.queue.ready.length) return { kind: "hand", text: hand(p), button: "Hand to agent" };
  return null;
}

/** What is ready to hand over while an earlier step is open, so that it stays in sight. */
export const alsoReady = (p: Project, step: NextStep | null): string => (step && step.kind !== "hand" && p.queue.ready.length ? hand(p) : "");
