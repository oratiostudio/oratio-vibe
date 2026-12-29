/** The Look back page: lessons of finished milestones, each as a rule to copy into AGENTS.md (docs/specs/companion.md, section 21). `look_back.rs` reads and writes them. */
import { versions } from "./release";
import type { Project } from "./types";

/** `rule`: the line to copy. `there`: AGENTS.md has exactly that line; null when the file could not be read. */
export interface Lesson { seq: number; text: string; at: string; rule: string; there: boolean | null }
export interface LookBackPage { milestones: Record<string, Lesson[]>; unread: "link" | "tooLong" | "unreadable" | null; unsure: boolean }

/** As in `look_back.rs`. */
export const MAX_LESSON = 200;
/** The words without a list marker and task box in front, as `look_back.rs` saves them. */
export const unlisted = (text: string): string => {
  const typed = text.trim();
  const rest = typed.replace(/^(?:[-*+]|\d{1,9}[.)])(?:\s+|$)/, "");
  return rest === typed ? typed : rest.replace(/^\[[ xX]\](?:\s+|$)/, "");
};

export interface LookedAt { name: string; done: number; total: number; finished: boolean }

/** The project's milestones, as the Release page takes them. */
export const lookedAt = (p: Project): LookedAt[] =>
  versions(p).flatMap((v) => {
    if (v.name === null) return [];
    const done = v.items.filter((i) => i.state === "done").length;
    return [{ name: v.name, done, total: v.items.length, finished: done === v.items.length }];
  });
