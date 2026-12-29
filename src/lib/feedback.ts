/** The Feedback page: open GitHub issues and pasted notes, to be turned into items (docs/specs/companion.md, section 18). `feedback.rs` reads both and words the item. */

/** `issue`: null for a pasted note, which has no title. `item`: the new item without a goal. `words`: whether it has the words of the feedback, has them without signs such as "#", or only names it. */
export interface Entry { id: string; issue: number | null; title: string; text: string; /** The text goes on. */ cut: boolean; at: string; item: string; words: "kept" | "signs" | "named" }
export interface Choice { id: string; text: string }
/** `goals`: those an item can be marked with. */
export interface FeedbackPage { notes: Entry[]; /** Why they could not be read. */ unread: string | null; goals: Choice[] }
export interface Issues { list: Entry[]; more: boolean; /** The repository has issues turned off. */ off: boolean }

/** As in `feedback.rs`. */
export const MAX_FEEDBACK = 2000;
/** How many characters too long a text is. The page says so, as a browser that cuts what is pasted would not. */
export const tooLong = (text: string): number => Math.max(0, [...text.trim()].length - MAX_FEEDBACK);
export const NO_GOAL = "none";

/** What the owner chose for one entry: "" is nothing yet. A goal that is no longer in the files is no choice, and without goals there is nothing to choose. */
export const chosenGoal = (picked: string | undefined, goals: Choice[]): string =>
  !goals.length ? NO_GOAL : picked === NO_GOAL || goals.some((g) => g.id === picked) ? picked! : "";

/** The new item with the mark that ties it to its goal (section 10). */
export const goalItem = (e: Entry, goal: string): string => (goal === NO_GOAL ? e.item : `${e.item} (goal: ${goal})`);
