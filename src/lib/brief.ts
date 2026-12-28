// The project brief: what the owner decided about the product, as a coding agent gets it (docs/specs/companion.md).
import { HIDDEN_TEXT } from "./org";

export type BriefPart = "purpose" | "users" | "notFor" | "goals" | "decisions" | "risks";
/** A section of a design document. `line` is the line of its heading. */
export interface BriefText { text: string; cut: boolean; file: string; line: number }
export interface BriefGoal { id: string; text: string; /** null: not written down. */ check: string | null; file: string; line: number }
export interface BriefOpen { id: string | null; text: string; /** Proposed, or done about the risk. */ answer: string | null; file: string; line: number }
export interface Brief {
  withheld: boolean; purpose: BriefText | null; users: BriefText | null; notFor: BriefText | null;
  goals: BriefGoal[]; decisions: BriefOpen[]; risks: BriefOpen[];
  /** `unnamed`: rows of a goals file without an id. `atLeast`: the numbers can be too low. */
  leftOut: { goals: number; decisions: number; risks: number; files: number; unnamed: number; atLeast: boolean };
  missing: BriefPart[]; /** It could not be told whether these are written down. */ notChecked: BriefPart[]; sources: string[]; /** There, and too long or not text. */ unread: string[];
}
/** `open`: agents get the text too, not only the names of the files. */
export interface BriefPage { brief: Brief; open: boolean }

export const BRIEF_PARTS: { id: BriefPart; label: string }[] = [
  { id: "purpose", label: "What it is for" }, { id: "users", label: "Who uses it" }, { id: "notFor", label: "What it will not do" },
  { id: "goals", label: "Goals" }, { id: "decisions", label: "Open decisions" }, { id: "risks", label: "Open risks" },
];

export interface BriefRow { id: string | null; text: string; /** Under the text. */ more: string[]; where: string }
/** One part as it is drawn. `none` says why it has no rows. */
export interface PartView { id: BriefPart; label: string; rows: BriefRow[]; none: string | null; left: string | null }

/** The parts as they may be shown. Masked, a row keeps its id and nothing else of the repository. */
export function partViews(b: Brief, masked: boolean): PartView[] {
  const shown = (s: string) => (masked ? HIDDEN_TEXT : s);
  const at = (r: { file: string; line: number }) => (masked ? "" : `${r.file}:${r.line}`);
  const answered = (word: string, a: string | null) => (a === null ? [] : [`${word}: ${shown(a)}`]);
  const open = (rows: BriefOpen[], word: string): BriefRow[] => rows.map((r) => ({ id: r.id, text: shown(r.text), more: answered(word, r.answer), where: at(r) }));
  const section = (t: BriefText | null): BriefRow[] => (t ? [{ id: null, text: shown(t.text), more: t.cut ? ["Shortened: the file says more."] : [], where: at(t) }] : []);
  const rows: Record<BriefPart, BriefRow[]> = {
    purpose: section(b.purpose), users: section(b.users), notFor: section(b.notFor),
    goals: b.goals.map((g) => ({ id: g.id, text: shown(g.text), more: [`Success check: ${g.check === null ? "not written down" : shown(g.check)}`], where: at(g) })),
    decisions: open(b.decisions, "Proposed"), risks: open(b.risks, "Mitigation"),
  };
  const left: Partial<Record<BriefPart, number>> = b.leftOut;
  return BRIEF_PARTS.map(({ id, label }) => ({
    id, label, rows: rows[id],
    none: rows[id].length ? null : b.missing.includes(id) ? "Not written down." : b.notChecked.includes(id) ? "Could not be told from the files that were read." : "None are open.",
    left: left[id] ? `${b.leftOut.atLeast ? "At least " : ""}${left[id]} more ${left[id] === 1 ? "is" : "are"} in the files. The brief leaves ${left[id] === 1 ? "it" : "them"} out to stay short.` : null,
  }));
}

/** Whether agents get the text, in words. */
export const reachText = (open: boolean): string => open
  ? "Coding agents get this text."
  : "Coding agents do not get this text: the repository is private, or not known to be public, and is not shared. They are told so, and which files to read.";
