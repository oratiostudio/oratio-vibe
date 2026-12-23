// Pure rules of the Landed view: the counts in its summary strip, what each count filters to, and a row after its files
// were read. Unknown is never counted as good or bad.
import type { Landed, LandedFiles, LandedRow, Visibility } from "./types";

export type LandedFilter = "changes" | "straight" | "checks" | "noReview" | "noItem";

/** Its pull request, or the commit that had none, was read, so "no linked item" can be said. */
const itemsRead = (r: LandedRow) => r.how.kind === "pull" || r.how.kind === "direct";
export const itemsUnread = (r: LandedRow) => r.items.length === 0 && !itemsRead(r);

/** Whether a row belongs under one of the summary counts. */
export function inFilter(row: LandedRow, filter: LandedFilter, itemsChecked: boolean): boolean {
  switch (filter) {
    case "changes": return true;
    // both reached the default branch without a pull request into it
    case "straight": return row.how.kind === "direct" || row.how.kind === "otherBranch";
    // cancelled checks vouch for nothing, so they count with missing ones
    case "checks": return row.checks === "failed" || row.checks === "cancelled" || row.checks === "none" || row.failedAfterMerge;
    case "noReview": return row.review.people === "none";
    case "noItem": return itemsChecked && itemsRead(row) && row.items.length === 0;
  }
}

/** The counts for the rows loaded so far. `noItem` is null when there are no work items to match. `notRead` is the rows
 *  where how it landed, the checks or the reviews are unknown: while it is above zero, a zero elsewhere is not an all clear. */
export function landedCounts(rows: LandedRow[], itemsChecked: boolean) {
  const count = (f: LandedFilter) => rows.filter((r) => inFilter(r, f, itemsChecked)).length;
  return {
    changes: rows.length, straight: count("straight"), checks: count("checks"), noReview: count("noReview"),
    noItem: itemsChecked ? count("noItem") : null,
    notRead: rows.filter((r) => r.how.kind === "unknown" || r.checks === "unknown" || r.review.people === "unknown").length,
  };
}

/** The row with the files read when it was opened. */
export function withFiles(row: LandedRow, files: LandedFiles): LandedRow {
  const rest = row.attention.filter((a) => a !== "riskyFiles");
  return { ...row, files, attention: files.flags.length ? [...rest, "riskyFiles"] : rest };
}

/** The pull request to read a row's files from; a row without one is read by its commit. */
export const filesNumber = (row: LandedRow): number | null => (row.how.kind === "pull" ? row.how.number : null);

/** The next, older page added under the ones shown. A change already listed is not listed twice. A page with no rows
 *  means the older changes could not be read, so they can be asked for again, and what it said is kept only until they
 *  are. A later page never loosens the privacy. */
export function addPage(shown: Landed, next: Landed): Landed {
  const key = (r: LandedRow) => (r.how.kind === "pull" ? `#${r.how.number}` : r.sha);
  const have = new Set(shown.rows.map(key));
  const strict = (["private", "internal"] as Visibility[]).find((v) => v === shown.visibility || v === next.visibility);
  const visibility = strict ?? next.visibility;
  if (!next.rows.length) return { ...shown, visibility: strict ?? shown.visibility, olderNotes: next.notes };
  return {
    ...next,
    github: shown.github === next.github ? next.github : "partial",
    visibility,
    defaultBranch: shown.defaultBranch ?? next.defaultBranch,
    older: next.older,
    notes: [...new Set([...shown.notes, ...next.notes])],
    rows: [...shown.rows, ...next.rows.filter((r) => !have.has(key(r)))],
  };
}

/** Whether titles, branch names, item text and file names are hidden. The scan and the Landed read are both asked. */
export function landedMasked(hidePrivate: boolean, projectPrivate: boolean, visibility: Visibility | undefined): boolean {
  return hidePrivate && (projectPrivate || visibility === "private" || visibility === "internal");
}

/** The rows for which a summary count cannot be told, so that a zero is not read as none. */
export function unreadFor(rows: LandedRow[], filter: LandedFilter): number {
  switch (filter) {
    case "straight": return rows.filter((r) => r.how.kind === "unknown").length;
    case "checks": return rows.filter((r) => r.checks === "unknown").length;
    case "noReview": return rows.filter((r) => r.review.people === "unknown").length;
    case "noItem": return rows.filter(itemsUnread).length;
    default: return 0;
  }
}

/** Something about the row was not read, or is not settled yet. */
export const notFullyRead = (r: LandedRow): boolean =>
  r.how.kind === "unknown" || r.checks === "unknown" || r.checks === "pending" || r.review.people === "unknown" || r.files.state !== "checked";

const changes = (n: number) => `${n} ${n === 1 ? "change" : "changes"}`;
const day = (when: number) => new Date(when * 1000).toISOString().slice(0, 10);

/** What is said about unread files. Opening a row is offered only when it can read them. */
export function filesNote(l: Landed): string {
  const of = l.rows.length;
  const unread = l.rows.filter((r) => r.files.state === "notChecked").length;
  const part = l.rows.filter((r) => r.files.state === "partial").length;
  const canOpen = l.github === "ok" || l.github === "partial";
  return [
    unread ? `Files are not checked for ${unread} of ${of}.${canOpen ? " Open a row to check them." : ""}` : "",
    part ? `Files are checked only in part for ${part} of ${of}.` : "",
  ].filter(Boolean).join(" ");
}

/** How far back the list goes. "All" is claimed only when nothing older is left and nothing was noted as missing. */
export function boundText(l: Landed): string {
  const n = l.rows.length;
  if (!n) return "";
  const times = l.rows.flatMap((r) => (r.when === null ? [] : [r.when]));
  const since = times.length ? `, back to ${day(Math.min(...times))}` : "";
  const all = !l.older && l.github === "ok" && !l.notes.length;
  return `${all ? (n === 1 ? "The only change" : `All ${changes(n)}`) : n === 1 ? "The last change" : `The last ${changes(n)}`}${since}.`;
}

/** The sentence above the list. It speaks only about the changes listed, and says when some of them were not fully read. */
export function headline(l: Landed): string {
  const n = l.rows.length;
  // said by the app only when it is certain, whether or not GitHub was asked
  if (!n) return l.notes.includes("No commits yet") ? "Nothing has landed yet" : "Nothing could be listed";
  const flagged = l.rows.filter((r) => r.attention.length).length;
  const unread = l.rows.filter(notFullyRead).length;
  const tail = unread ? `; ${unread} not fully checked` : "";
  if (flagged) return `${flagged} of the last ${changes(n)} ${flagged === 1 ? "needs" : "need"} a look${tail}`;
  if (unread === n) return n === 1 ? "The last change is not fully checked" : `None of the last ${n} changes is fully checked`;
  return `Nothing flagged in the last ${changes(n)}${tail}`;
}
