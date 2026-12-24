// The survey of the guided start: what the files cannot say, asked with multiple-choice questions. Kept in the record by `survey.rs`; the words are shared.
import words from "../../crates/project-core/src/survey.json";

export interface SurveyChoice { id: string; label: string; means: string; recommended?: boolean }
export interface SurveyQuestion { id: string; need: string; ask: string; /** Asked only once `question` has another answer than `not`. */ when?: { question: string; not: string }; choices: SurveyChoice[] }
export interface SurveyAnswer { /** null: in own words. */ choice: string | null; text: string | null; at: string }
export interface Survey { /** When the notice was accepted. */ accepted: string | null; answers: Record<string, SurveyAnswer>; aside: Record<string, { why: string; at: string }> }

export const NOTICE: string[] = words.disclaimer;
export const MAX_ANSWER = 500;
const ALL = words.questions as SurveyQuestion[];

/** The questions asked now: two of them depend on an earlier answer. */
export const asked = (s: Survey): SurveyQuestion[] =>
  ALL.filter((q) => !q.when || (s.answers[q.when.question] && s.answers[q.when.question].choice !== q.when.not));

export const openCount = (s: Survey): number => asked(s).filter((q) => !s.answers[q.id]).length;

/** The next question without an answer after this one, from the start again if need be; null when all have one. */
export function nextOpen(s: Survey, after: string | null): string | null {
  const all = asked(s), at = all.findIndex((q) => q.id === after) + 1;
  return [...all.slice(at), ...all.slice(0, at)].find((q) => !s.answers[q.id])?.id ?? null;
}

/** The neighbour in the list, whether or not it has an answer. */
export function step(s: Survey, from: string, by: -1 | 1): string | null {
  const all = asked(s);
  return all[all.findIndex((q) => q.id === from) + by]?.id ?? null;
}

export const answerText = (q: SurveyQuestion, a: SurveyAnswer): string => q.choices.find((c) => c.id === a.choice)?.label ?? a.text ?? "";

export function startText(s: Survey): string {
  const all = asked(s).length, open = openCount(s);
  if (open === all) return `${all} questions about what the files cannot say.`;
  return open ? `${all - open} of ${all} questions answered.` : `All ${all} questions are answered.`;
}
export const startLabel = (s: Survey): string => (openCount(s) === 0 ? "Change answers" : openCount(s) === asked(s).length ? "Answer the questions" : "Go on answering");
