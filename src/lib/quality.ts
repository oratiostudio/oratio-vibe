// The Quality bar page: the checks for the project's kind of app and what its `QUALITY.md` says (docs/specs/companion.md, section 12).
import { HIDDEN_TEXT } from "./org";
import words from "../../crates/project-core/src/survey.json";

export type Area = "security" | "privacy" | "accessibility" | "speed";
export type Said = "done" | "notDone" | "missing";
export interface Check { id: string; area: Area; /** The app's own words. */ text: string; said: Said; note: string | null; /** The note says more. */ cut: boolean; line: number | null }
export interface Quality {
  /** null: the owner has not picked one of the kinds. */
  kind: string | null;
  file: string | null; unread: "link" | "tooLong" | "unreadable" | null; checks: Check[];
  /** Checkbox lines that were not counted. */
  others: number; template: string;
}

export const AREA_LABELS: Record<Area, string> = { security: "Security", privacy: "Privacy", accessibility: "Accessibility", speed: "Speed" };
export const SAID_TEXT: Record<Said, string> = { done: "Done, says the project", notDone: "Not done", missing: "Not mentioned" };
const WHY_UNREAD = { link: "it is a link, or is reached through one", tooLong: "it is too long", unreadable: "it is not a text file that can be opened" } as const;

export const kindLabel = (kind: string): string => words.questions.find((q) => q.id === "kind")?.choices.find((c) => c.id === kind)?.label ?? kind;

export interface Row { id: string; text: string; state: string; done: boolean; note: string | null; cut: boolean; where: string }

/** The checks by area as they may be shown. Masked, nothing of the file's text is in them. */
export function areas(q: Quality, masked: boolean): { area: Area; label: string; rows: Row[] }[] {
  return (Object.keys(AREA_LABELS) as Area[]).map((area) => ({
    area, label: AREA_LABELS[area],
    rows: q.checks.filter((c) => c.area === area).map((c) => ({
      id: c.id, text: c.text, done: c.said === "done", state: q.unread ? "Not read" : SAID_TEXT[c.said],
      note: c.note === null ? null : masked ? HIDDEN_TEXT : c.note, cut: !masked && c.cut,
      where: masked || c.line === null ? "" : `${q.file}:${c.line}`,
    })),
  })).filter((a) => a.rows.length > 0);
}

/** What the page says above the checks. */
export function notes(q: Quality): string[] {
  const out: string[] = [];
  const done = q.checks.filter((c) => c.said === "done").length;
  if (q.unread) out.push(`${q.file} was not read: ${WHY_UNREAD[q.unread]}.`);
  else {
    if (q.file === null) out.push("This project has no QUALITY.md or docs/QUALITY.md yet. Copy the template below into a new file of that name.");
    const open = q.checks.length - done;
    out.push(`${done} of ${q.checks.length} checks are ticked.${open === 0 ? "" : ` ${open} ${open === 1 ? "is" : "are"} not.`}`);
    if (q.others > 0) out.push(`Checkbox lines that were not counted, because they are not in the form or name no check of this list: ${q.others}.`);
  }
  return out;
}
