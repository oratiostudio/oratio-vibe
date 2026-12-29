/** The Feedback page: open GitHub issues and pasted notes, to be turned into items (docs/specs/companion.md, section 18). `feedback.rs` reads both and words the item. */

/** `issue`: null for a pasted note, which has no title. `item`: the new item without a goal. `worded`: false when it only names the feedback. */
export interface Entry { id: string; issue: number | null; title: string; text: string; /** The text goes on. */ cut: boolean; at: string; item: string; worded: boolean }
export interface Choice { id: string; text: string }
/** `goals`: those an item can be marked with. */
export interface FeedbackPage { notes: Entry[]; goals: Choice[] }
export interface Issues { list: Entry[]; more: boolean; /** The repository has issues turned off. */ off: boolean }

/** As in `feedback.rs`. */
export const MAX_FEEDBACK = 2000;
export const NO_GOAL = "none";

/** What the owner chose for one entry: "" is nothing yet. A goal that is no longer in the files is no choice, and without goals there is nothing to choose. */
export const chosenGoal = (picked: string | undefined, goals: Choice[]): string =>
  !goals.length ? NO_GOAL : picked === NO_GOAL || goals.some((g) => g.id === picked) ? picked! : "";

/** The new item with the mark that ties it to its goal (section 10). */
export const goalItem = (e: Entry, goal: string): string => (goal === NO_GOAL ? e.item : `${e.item} (goal: ${goal})`);
