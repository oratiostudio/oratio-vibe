// The survey of the guided start: what the files cannot say, asked with multiple-choice questions. Kept in the record by `survey.rs`; the words are shared.
import words from "../../crates/project-core/src/survey.json";

export interface SurveyChoice { id: string; label: string; means: string; recommended?: boolean; /** The question for the names that belong to this answer. */ names?: string }
export interface SurveyQuestion { id: string; need: string; ask: string; /** Asked only once `question` has another answer than `not`; with `early` also while it has none. */ when?: { question: string; not: string; early?: boolean }; choices: SurveyChoice[] }
export interface SurveyAnswer { /** null: in own words. */ choice: string | null; text: string | null; /** Programs. */ names?: string[]; /** Saved as an AI tool had suggested it. */ suggested?: boolean; at: string }
export interface Survey { /** When the notice was accepted. */ accepted: string | null; answers: Record<string, SurveyAnswer>; aside: Record<string, { why: string; at: string }> }

/** What a connected AI tool suggests for one question of a listed project, and what in the project shows it. */
export interface WaitingAnswer { question: string; choice: string | null; text: string | null; names: string[]; why: string }
export interface SurveySuggestions { on: boolean; waiting: WaitingAnswer[] }

export const NOTICE: string[] = words.disclaimer;
export const MAX_ANSWER = 500;
const ALL = words.questions as SurveyQuestion[];

/** The questions asked now: some depend on an earlier answer. */
export const asked = (s: Survey): SurveyQuestion[] =>
  ALL.filter(({ when }) => !when || (s.answers[when.question] ? s.answers[when.question].choice !== when.not : !!when.early));

/** Answered, and with names where the answer asks for them. */
export function isAnswered(s: Survey, q: SurveyQuestion): boolean {
  const a = s.answers[q.id];
  return !!a && (!q.choices.find((c) => c.id === a.choice)?.names || !!a.names?.length);
}

/** One name on each line; a comma also ends one, but not before "optional", which belongs to the name. */
export const namesOf = (text: string): string[] => [...new Set(text.replace(/,[^\S\n]*(?=\(?optional\)?[^\S\n]*(?:[\n,]|$))/gi, " ").split(/[\n,]/).map((n) => n.trim()).filter(Boolean))];

/** Whether what is on the form differs from the saved answer, so that leaving would lose it. `names` is "" for a choice that asks for none. */
export function isChanged(old: SurveyAnswer | undefined, pick: string | null, text: string, names: string): boolean {
  if (pick === null) return false;
  if (!old) return pick !== "own" || text.trim() !== "";
  if (pick !== (old.choice ?? "own")) return true;
  if (pick === "own") return text.trim() !== (old.text ?? "").trim();
  return namesOf(names).join("\n") !== namesOf((old.names ?? []).join("\n")).join("\n");
}

export const openCount = (s: Survey): number => asked(s).filter((q) => !isAnswered(s, q)).length;

/** The next question without an answer after this one, from the start again if need be; null when all have one. */
export function nextOpen(s: Survey, after: string | null): string | null {
  const all = asked(s), at = all.findIndex((q) => q.id === after) + 1;
  return [...all.slice(at), ...all.slice(0, at)].find((q) => !isAnswered(s, q))?.id ?? null;
}

/** The neighbour in the list, whether or not it has an answer. */
export function step(s: Survey, from: string, by: -1 | 1): string | null {
  const all = asked(s);
  return all[all.findIndex((q) => q.id === from) + by]?.id ?? null;
}

export const answerText = (q: SurveyQuestion, a: SurveyAnswer): string => [q.choices.find((c) => c.id === a.choice)?.label ?? a.text ?? "", a.names?.join(", ")].filter(Boolean).join(": ");

/** The suggestions that wait, and the questions that are left for the owner alone. */
export function split(s: Survey, waiting: WaitingAnswer[]): { filled: { q: SurveyQuestion; a: WaitingAnswer }[]; yours: SurveyQuestion[] } {
  const both: Survey = { ...s, answers: { ...Object.fromEntries(waiting.map((w) => [w.question, { ...w, at: "" }])), ...s.answers } };
  const all = asked(both);
  return {
    filled: all.flatMap((q) => { const a = s.answers[q.id] ? undefined : waiting.find((w) => w.question === q.id); return a ? [{ q, a }] : []; }),
    yours: all.filter((q) => !isAnswered(s, q) && !waiting.some((w) => w.question === q.id && !s.answers[q.id])),
  };
}

export function startText(s: Survey): string {
  const all = asked(s).length, open = openCount(s);
  if (open === all) return `${all} questions about what the files cannot say.`;
  return open ? `${all - open} of ${all} questions answered.` : `All ${all} questions are answered.`;
}
/** The flag on a card, a project page and Home. No number under Hide private: it would tell whether personal data is kept. */
export const unansweredText = (n: number, masked: boolean): string => (masked ? "Questions unanswered" : `${n} ${n === 1 ? "question" : "questions"} unanswered`);
export const startLabel = (s: Survey): string => (openCount(s) === 0 ? "Change answers" : openCount(s) === asked(s).length ? "Answer the questions" : "Go on answering");
