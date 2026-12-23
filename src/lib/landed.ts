// Pure rules of the Landed view: the counts in its summary strip, what each count filters to, and a row after its files
// were read. Unknown is never counted as good or bad.
import type { Landed, LandedFiles, LandedRow, Visibility } from "./types";

export type LandedFilter = "changes" | "straight" | "checks" | "noReview" | "noItem";

/** Whether a row belongs under one of the summary counts. */
export function inFilter(row: LandedRow, filter: LandedFilter, itemsChecked: boolean): boolean {
  switch (filter) {
    case "changes": return true;
    case "straight": return row.how.kind === "direct";
    case "checks": return row.checks === "failed" || row.checks === "none";
    case "noReview": return row.review.people === "none";
    case "noItem": return itemsChecked && row.items.length === 0;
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

/** The next, older page added under the ones shown. A change already listed is not listed twice. A page with no rows
 *  means the older changes could not be read, so they can be asked for again. A later page never loosens the privacy. */
export function addPage(shown: Landed, next: Landed): Landed {
  const key = (r: LandedRow) => (r.how.kind === "pull" ? `#${r.how.number}` : r.sha);
  const have = new Set(shown.rows.map(key));
  const strict = (["private", "internal"] as Visibility[]).find((v) => v === shown.visibility || v === next.visibility);
  return {
    ...next,
    github: shown.github === next.github ? next.github : "partial",
    visibility: strict ?? next.visibility,
    defaultBranch: shown.defaultBranch ?? next.defaultBranch,
    older: next.rows.length ? next.older : shown.older,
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
    default: return 0;
  }
}

/** Something about the row was not read, or is not settled yet. */
export const notFullyRead = (r: LandedRow): boolean =>
  r.how.kind === "unknown" || r.checks === "unknown" || r.checks === "pending" || r.review.people === "unknown" || r.files.state !== "checked";

const changes = (n: number) => `${n} ${n === 1 ? "change" : "changes"}`;
const day = (when: number) => new Date(when * 1000).toISOString().slice(0, 10);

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
  if (!n) return l.github === "ok" && l.notes.every((x) => x === "No commits yet") ? "Nothing has landed yet" : "Nothing could be listed";
  const flagged = l.rows.filter((r) => r.attention.length).length;
  const unread = l.rows.filter(notFullyRead).length;
  const tail = unread ? `; ${unread} not fully checked` : "";
  if (flagged) return `${flagged} of the last ${changes(n)} ${flagged === 1 ? "needs" : "need"} a look${tail}`;
  if (unread === n) return n === 1 ? "The last change is not fully checked" : `None of the last ${n} changes is fully checked`;
  return `Nothing flagged in the last ${changes(n)}${tail}`;
}
