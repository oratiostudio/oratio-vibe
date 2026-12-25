// "Is this project ready?": what a project should have before new work starts. Worked out in `readiness.rs`; the words are shared.
import questions from "../../crates/project-core/src/readiness.json";

export type NeedState = "met" | "missing" | "notChecked" | "setAside";
export interface Need { id: string; state: NeedState; /** In fixed words. */ detail: string; /** File, tool and language names, and what the owner answered: as private as an item's text. */ found: string[]; /** Set when something the owner said changed it: what it would be without. */ without?: { state: NeedState; detail: string } | null }
export interface NeedQuestion { id: string; required: boolean; ask: string; why: string; fix: string; /** What the app can draft for it when it is not there. */ file?: string; /** The work item for what a draft cannot meet. */ row?: string }

export const NEED_QUESTIONS: Record<string, NeedQuestion> = Object.fromEntries((questions as NeedQuestion[]).map((q) => [q.id, q]));

export const NEED_MARK: Record<NeedState, { glyph: string; word: string; tone: string }> = {
  missing: { glyph: "✕", word: "Missing", tone: "danger" },
  notChecked: { glyph: "?", word: "Not checked", tone: "attention" },
  setAside: { glyph: "–", word: "Set aside", tone: "muted" },
  met: { glyph: "✓", word: "Met", tone: "success" },
};
const ORDER: NeedState[] = ["missing", "notChecked", "setAside", "met"];

/** The required or the recommended ones, what is missing first. One this version has no question for is left out. */
export const needsOf = (all: Need[], required: boolean): Need[] =>
  ORDER.flatMap((s) => all.filter((n) => n.state === s && NEED_QUESTIONS[n.id]?.required === required));

/** Under Hide private: the list as it is with nothing answered or set aside, and without names. As `hide_answers` in `readiness.rs`. */
export const hideAnswers = (all: Need[]): Need[] =>
  all.filter((n) => n.id !== "dataCare" && n.id !== "dataAccess")
    .map((n) => ({ ...n, ...n.without, found: [] }));

/** After a failed read of GitHub: what the files say now, with what GitHub said before. */
export const keepGithub = (old: Need[], now: Need[]): Need[] =>
  now.map((n) => ((n.id === "protected" || n.id === "alerts") && n.state === "notChecked" && old.find((o) => o.id === n.id)) || n);

const count = (all: Need[], s: NeedState) => all.filter((n) => n.state === s).length;

/** Only "every … is met" when each one was seen. */
export function readyText(all: Need[]): string {
  // tests are not asked of documents
  const required = needsOf(all, true).filter((n) => n.state !== "setAside");
  const missing = count(required, "missing"), open = count(required, "notChecked");
  if (!missing && !open) return `All ${required.length} required things are there.`;
  return `${[missing && `${missing} of ${required.length} required things ${missing === 1 ? "is" : "are"} missing`, open && `${open} ${missing ? "" : `of ${required.length} required things `}${open === 1 ? "was" : "were"} not checked`].filter(Boolean).join(", ")}.`;
}

/** For a project's card: how many required things are known to be missing. "" when none is. */
export function missingText(all: Need[] | undefined): string {
  const n = count(needsOf(all ?? [], true), "missing");
  return n ? `${n} required ${n === 1 ? "thing" : "things"} missing` : "";
}
