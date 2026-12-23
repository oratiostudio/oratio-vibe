// Pure rules of the Landed view: the counts in its summary strip, what each count filters to, and a row after its files
// were read. Unknown is never counted as good or bad.
import type { Landed, LandedFiles, LandedRow } from "./types";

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

/** The next, older page added under the ones shown. A change already listed is not listed twice. */
export function addPage(shown: Landed, next: Landed): Landed {
  const key = (r: LandedRow) => (r.how.kind === "pull" ? `#${r.how.number}` : r.sha);
  const have = new Set(shown.rows.map(key));
  return {
    ...next,
    github: shown.github === next.github ? next.github : "partial",
    notes: [...new Set([...shown.notes, ...next.notes])],
    rows: [...shown.rows, ...next.rows.filter((r) => !have.has(key(r)))],
  };
}
