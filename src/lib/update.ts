/** What `update_look_cmd` answers (`src-tauri/src/update.rs`). */
export interface Incoming { branch: string; from: string; head: string; target: string; count: number; subjects: string[]; agentsUnchecked: boolean }

const commits = (n: number) => `${n} ${n === 1 ? "commit" : "commits"}`;

export function incomingText(i: Incoming, masked: boolean): string {
  const where = masked ? "this branch" : `${i.branch}, from ${i.from}`;
  const more = !masked && i.count > i.subjects.length ? ` The newest ${i.subjects.length} are listed.` : "";
  return `${commits(i.count)} will come into ${where}.${more}`;
}

export const UNCHECKED = "The app cannot look for every coding agent on this computer. Close any that work in this folder before you pull.";
export const HIDDEN_WHY = "Not pulled. Show private information to read why.";

/** A pull fetches first: what says why that failed is about fetching, so say what it means here. */
export const fetchFailedText = (why: string): string => `Not pulled: a pull fetches first, and that failed. ${why.replace("Use git fetch in a terminal.", "To pull, run git pull --ff-only in a terminal.")}`;

/** What is shown of an outcome: an error can name branches, so none is shown while private information is hidden. */
export const shownMessage = (msg: { ok: boolean; text: string }, masked: boolean): string => (!msg.ok && masked ? HIDDEN_WHY : msg.text);

/** The message a page keeps after a pull. `current`: the folder has been seen up to date since. */
export interface Pulled { text: string; current: boolean }

/** Kept until the folder is behind again, after having been up to date. */
export function keepPulled(p: Pulled | null, behind: number): Pulled | null {
  if (!p) return null;
  if (behind === 0) return p.current ? p : { ...p, current: true };
  return p.current ? null : p;
}

export const updatedText = (n: number): string => (n ? `Pulled: ${commits(n)} came in.` : "This folder is already up to date with its branch on GitHub.");
