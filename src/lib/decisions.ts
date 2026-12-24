// The decisions and risks a project wrote down in its own files.
import { HIDDEN_TEXT, isPrivate } from "./org";
import type { DecisionEntry, Project } from "./types";

/** One row with the project it is from. `hidden`: its texts are masked on screen. */
export interface LogRow { project: string; path: string; e: DecisionEntry; hidden: boolean }

const ORDER: Record<DecisionEntry["state"], number> = { open: 0, closed: 1, withdrawn: 2 };
export const STATE_WORD: Record<DecisionEntry["kind"], Record<DecisionEntry["state"], string>> = {
  decision: { open: "Open decision", closed: "Decided", withdrawn: "Withdrawn decision" },
  risk: { open: "Open risk", closed: "Closed risk", withdrawn: "Withdrawn risk" },
};

/** Open ones first, then the newest. A row without a date comes after the dated ones, in the order of its file. */
export function logRows(projects: Project[], hidePrivate: boolean): LogRow[] {
  return projects
    .flatMap((p) => (p.log ?? []).map((e) => {
      const hidden = hidePrivate && isPrivate(p);
      return { project: hidden ? "Private project" : p.name, path: p.path, e, hidden };
    }))
    .sort((a, b) => ORDER[a.e.state] - ORDER[b.e.state] || (b.e.date ?? "").localeCompare(a.e.date ?? ""));
}

export const openRisks = (projects: Project[]): number => projects.reduce((n, p) => n + (p.log ?? []).filter((e) => e.kind === "risk" && e.state === "open").length, 0);

/** The facts under a row. What the file does not say is said as not recorded, never left to be guessed. */
export function factsOf({ e, hidden }: LogRow): string[] {
  const who = e.by === null ? null : hidden ? HIDDEN_TEXT : e.by;
  return [
    e.date ?? "Date not recorded",
    e.kind === "risk" ? (who ? `Looked after by ${who}` : "Nobody named") : who ? `${e.state === "open" ? "To be decided by" : "Decided by"} ${who}` : e.state === "closed" ? "Decider not recorded" : "",
    e.items.length ? `Work items: ${e.items.join(", ")}` : "",
    hidden ? "" : `${e.file}:${e.line}`,
  ].filter(Boolean);
}
