// The Release page: what a version holds, what is written down about it before a release, and a draft of its notes
// (docs/specs/companion.md, section 16). A version is what the project's files already say: a milestone, or the first release above the
// cut line. Nothing is released, and nothing is guessed.
import { titleOf } from "./format";
import { milestones } from "./planning";
import { hasCut, isRow, releaseOf } from "./priorities";
import { isCut, type Marks } from "./tryIt";
import type { Item, Project } from "./types";

/** As `release.rs` reads it. */
export interface Rollback { file: string | null; unread: "link" | "tooLong" | "unreadable" | null; text: string | null; cut: boolean; template: string }

/** `name`: the milestone as written; null for the first release. */
export interface Version { key: string; name: string | null; items: Item[] }

/** Rows that are drawn of one list, and items that the draft of the notes names at most. */
export const LIST_MAX = 30;
export const NOTES_MAX = 200;

/** The first release where a file has a cut line, then each milestone, in the order of the Milestones page. */
export function versions(p: Project): Version[] {
  const first: Version[] = hasCut(p) ? [{ key: "cut", name: null, items: p.items.filter((i) => isRow(i) && releaseOf(p, i) === "first") }] : [];
  const named = milestones(p).flatMap((m) => (m.name === null ? [] : [{ key: `m:${m.name}`, name: m.name, items: m.rows.map((r) => r.item).filter(isRow) }]));
  return [...first, ...named.filter((v) => v.items.length > 0)];
}

/** Open rows that may belong to the version and do not say so: in a file without a cut line, or with no milestone. */
export function unplaced(p: Project, v: Version): number {
  const open = p.items.filter((i) => isRow(i) && i.state !== "done");
  return open.filter((i) => (v.name === null ? releaseOf(p, i) === "unsaid" : p.planned?.[i.id]?.milestone === undefined)).length;
}

/** What the Try it marks say of the items of a version. */
export interface Tried { passed: Item[]; failed: Item[]; changed: Item[]; untried: Item[]; /** The check was cut off, so it cannot be marked. */ unmarkable: Item[]; /** No "done when" is written. */ noCheck: Item[] }

export function tried(items: Item[], marks: Marks): Tried {
  const out: Tried = { passed: [], failed: [], changed: [], untried: [], unmarkable: [], noCheck: [] };
  for (const i of items) {
    const state = marks.items[i.id]?.state;
    if (!i.doneWhen) out.noCheck.push(i);
    else if (isCut(i.doneWhen)) out.unmarkable.push(i);
    else if (state === "pass") out.passed.push(i);
    else if (state === "fail") out.failed.push(i);
    else if (state === "changed") out.changed.push(i);
    else out.untried.push(i);
  }
  return out;
}

/** Owners, dates and milestones written in a row are for planning, not for the people who read release notes. */
const PLANNING = /\s*\((?:owner|due|milestone):[^()]*(?:\)|…$)/gi;
/** A backslash and what Markdown or HTML would read in an item's words. */
const escaped = (s: string): string => s.replace(/[\\`*_[\]<>]/g, "\\$&");

/** The whole title of an item: a long row's short text is cut, which could cut a mark in two. */
const wholeTitle = (p: Project, i: Item): string => {
  // a table's title can hold the cell of an Owner, Due or Milestone column: "Export — Ann"
  const { owner, due, badDue, milestone } = p.planned?.[i.id] ?? {};
  const whole = (i.fullText ?? titleOf(i)).replace(/\*\*|`/g, "").replace(PLANNING, "");
  return whole.split(" — ").filter((part, n) => n === 0 || ![owner, due, badDue, milestone].includes(part.trim())).join(" — ").trim();
};

/** A draft from the done items, as Markdown, to copy and rewrite. Null when none is done. */
export function releaseNotes(p: Project, v: Version): string | null {
  const done = v.items.filter((i) => i.state === "done");
  if (!done.length) return null;
  const lines = done.slice(0, NOTES_MAX).map((i) => `- ${escaped(wholeTitle(p, i))}`);
  if (done.length > NOTES_MAX) lines.push(`- and ${done.length - NOTES_MAX} more`);
  return `## ${v.name === null ? "First release" : escaped(v.name)}\n\n${lines.join("\n")}\n`;
}
