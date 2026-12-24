// Pure rules of the permanent record: what the Landed tab says about it, and its export form.
import { AGENT_NAMES } from "./agents";
import { BOT_NAMES, BOTS, CHECKS, howText, MERGED, PEOPLE } from "./landed";
import { FLAGS } from "./live";
import { HIDDEN_TEXT } from "./org";
import type { AgentName, AuditRange, LandedHow, LandedReviewState, LandedRow, PullFlagKind, RecordApproval, RecordCorrection, RecordPage, RecordStatus } from "./types";

export type RecordEntry = RecordPage["entries"][number];

/** Local midnight at the start of a `YYYY-MM-DD` day, plus `add` days, in seconds since the Unix epoch. */
function midnight(day: string, add: number): number {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d + add).getTime() / 1000;
}

/** The range for the export, both days included, in this computer's time zone. `null` leaves that side open. */
export function auditRange(fromDay: string | null, toDay: string | null, timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"): AuditRange {
  return {
    fromDay, toDay, timeZone,
    fromSecs: fromDay ? midnight(fromDay, 0) : null,
    toSecs: toDay ? midnight(toDay, 1) : null,
  };
}

export type RangePreset = "month" | "quarter" | "everything";
export const PRESETS: [RangePreset, string][] = [["month", "Last 30 days"], ["quarter", "This quarter"], ["everything", "Everything"]];

const pad = (n: number) => String(n).padStart(2, "0");
/** The local calendar day, `YYYY-MM-DD`. */
export const localDay = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** The first and last day of a preset, as the date fields hold them; empty leaves that side open. */
export function presetDays(preset: RangePreset, today = new Date()): { from: string; to: string } {
  if (preset === "everything") return { from: "", to: "" };
  const y = today.getFullYear(), m = today.getMonth();
  const from = preset === "month" ? new Date(y, m, today.getDate() - 29) : new Date(y, m - (m % 3), 1);
  return { from: localDay(from), to: localDay(today) };
}

/** What the export form has chosen: a preset, worked out each time it is used so it does not go stale over midnight, or
 *  the two dates as typed. */
export type RangeChoice = RangePreset | { from: string; to: string };
export const daysOf = (c: RangeChoice, today = new Date()) => (typeof c === "string" ? presetDays(c, today) : c);

/** The range a saved file was made for, so it is not taken for the one now chosen. */
export const rangeText = ({ from, to }: { from: string; to: string }) =>
  from || to ? `${from || "the beginning of the record"} to ${to || "now"}` : "everything recorded";

const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** The line that says what is saved. It never says "nothing" about a record it could not read. */
export function savedText(s: RecordStatus, /** The list came from GitHub: only what lands there is saved by itself. */ online: boolean): string {
  const lead = "Changes are saved on this computer each time this list is read" + (online ? ", and by itself when something lands while the app runs with GitHub PRs on." : ".");
  const launches = s.launches ?? 0;
  if (!s.changes && !s.approvals && !launches) return s.warning || s.damaged || s.truncated ? lead : `${lead} Nothing is saved yet.`;
  const since = s.since ? `, since ${localDay(new Date(s.since))}` : "";
  return `${lead} ${s.truncated ? "At least " : ""}${count(s.changes, "change")}${launches ? "," : " and"} ${count(s.approvals, "run approval")}${launches ? ` and ${count(launches, "session")}` : ""} so far${since}.`;
}

/** The counts after a run approval, on the status from the last reading of Landed. That reading's own warnings stay,
 *  and a record that could not be read now changes nothing. */
export function withApprovals(shown: RecordStatus, now: RecordStatus): RecordStatus {
  if (now.warning && !now.approvals && !now.launches) return shown;
  return { ...shown, approvals: now.approvals, launches: now.launches, since: shown.since ?? now.since };
}

/** What could not be read in the record, in words. */
export function problemTexts(s: RecordStatus): string[] {
  const listed = s.damagedLines.join(", ");
  return [
    s.warning ?? "",
    s.damaged ? `${count(s.damaged, "line")} of the record ${s.damaged === 1 ? "is damaged and was" : "are damaged and were"} not read (line ${listed}${s.damaged > s.damagedLines.length ? " and more" : ""}). ${s.damaged === 1 ? "It is" : "They are"} left in the file.` : "",
    s.unknownKinds ? `${count(s.unknownKinds, "line was", "lines were")} written by a version of the app that knows more. ${s.unknownKinds === 1 ? "It is" : "They are"} kept and not shown.` : "",
  ].filter(Boolean);
}

const entryKey = (e: RecordEntry) => (e.kind === "change" ? e.sha : `${e.runId}@${e.approvedAt}`);

/** An answer that says the record could not be read: it has nothing in it, which is not an empty record. */
const failed = (p: RecordPage) => !!p.status.warning && p.total === 0 && p.entries.length === 0;

/** An older page of the saved record added under the newer ones. What was added meanwhile can shift the pages, so
 *  nothing is listed twice. A page that could not be read only adds its warning, so it can be asked for again. */
export function addRecordPage(shown: RecordPage, next: RecordPage): RecordPage {
  if (failed(next)) return keepShown(shown, next);
  const have = new Set(shown.entries.map(entryKey));
  return { ...next, entries: [...shown.entries, ...next.entries.filter((e) => !have.has(entryKey(e)))] };
}

/** What was shown, with the warning of an answer that could not be read. */
function keepShown(shown: RecordPage, next: RecordPage): RecordPage {
  return { ...shown, status: { ...shown.status, warning: next.status.warning } };
}

/** The record from the newest entry until at least `want` are read, so that reading it again keeps the older entries
 *  that were on screen. `shown` is kept when nothing can be read. */
export async function readRecord(page: (offset: number) => Promise<RecordPage>, shown: RecordPage | null): Promise<RecordPage> {
  const want = shown?.entries.length ?? 0;
  let all = await page(0);
  if (shown && failed(all)) return keepShown(shown, all);
  while (all.next !== null && all.entries.length < want) {
    const had = all.entries.length;
    const next = await page(all.next);
    // a later page that cannot be read would drop older entries that are on screen
    if (shown && failed(next)) return keepShown(shown, next);
    all = addRecordPage(all, next);
    if (all.entries.length === had) break;
  }
  return all;
}

/** Linked item ids; a row without one is kept as `#` and a hash, which says nothing to a reader. */
export function itemsText(ids: string[]): string {
  const named = ids.filter((id) => !id.startsWith("#"));
  const unnamed = ids.length - named.length;
  return [...named, ...(unnamed ? [`${count(unnamed, "linked item")} without an id`] : [])].join(", ");
}

/** Limits asked of a run; money is never recorded. */
export function limitsText(l: RecordApproval["limits"]): string {
  const all: [number | null, string][] = [
    [l.perItemMinutes, "minutes per item"], [l.runMinutes, "minutes per run"],
    [l.perItemTokens, "tokens per item"], [l.runTokens, "tokens per run"],
  ];
  return all.flatMap(([n, what]) => (n === null ? [] : [`${n.toLocaleString("en-US")} ${what}`])).join(", ") || "none";
}

const FIELDS: Record<string, string> = {
  title: "Title", when: "Landed", commits: "Commits", how: "How it landed", agents: "Agent signs", models: "Models named", bot: "Opened by a bot",
  mergedBy: "Merge", checks: "Checks", failedAfterMerge: "Failed on the merged commit", cancelledAfterMerge: "Cancelled on the merged commit",
  afterOpen: "Checks on the merged commit",
  reviewPeople: "Review", reviewBots: "Bot review", items: "Work items", runs: "Sessions named", files: "Changed files", also: "Other commits", partOf: "Part of",
};

function valueText(field: string, v: unknown, branch: string | null, masked: boolean): string {
  if (field === "afterOpen") return v === "pending" ? "not finished" : v ? "not checked" : "nothing outstanding";
  if (v === null || v === undefined) return "not known";
  const list = <T>(say: (x: T) => string) => (v as T[]).map(say).join(", ") || "none";
  switch (field) {
    case "title": return masked ? HIDDEN_TEXT : String(v);
    case "how": return howText(v as LandedHow, branch, masked);
    case "checks": return CHECKS[v as LandedRow["checks"]]?.word ?? String(v);
    case "reviewPeople": return PEOPLE[v as LandedReviewState]?.word ?? String(v);
    case "reviewBots": return BOTS[v as LandedReviewState] ?? String(v);
    case "mergedBy": return MERGED[v as LandedRow["mergedBy"]] || "No pull request";
    case "bot": return BOT_NAMES[v as keyof typeof BOT_NAMES] ?? String(v);
    case "when": return localDay(new Date((v as number) * 1000));
    case "items": return itemsText((v as { id: string }[]).map((i) => i.id)) || "none";
    case "agents": return list<{ agent: AgentName }>((a) => AGENT_NAMES[a.agent] ?? a.agent);
    case "runs":
    case "models": return list<string>((m) => m);
    case "also": return list<string>((s) => s.slice(0, 7));
    case "partOf": return String(v).slice(0, 7);
    case "files": {
      const f = v as { state: string; flags: Partial<Record<PullFlagKind, number>> };
      const flags = Object.entries(f.flags).map(([k, n]) => `${FLAGS[k as PullFlagKind] ?? k} (${count(n, "file")})`);
      return [f.state === "checked" ? "Checked" : "Partly checked", ...flags].join(", ");
    }
    default: return typeof v === "boolean" ? (v ? "yes" : "no") : String(v);
  }
}

/** One correction as "field: old → new" lines. Titles and branch names in it are repository text, so they are hidden
 *  with the rest. */
export function correctionLines(c: RecordCorrection, branch: string | null, masked: boolean): string[] {
  return Object.entries(c.changes).map(([field, v]) =>
    `${FIELDS[field] ?? field}: ${valueText(field, v.old, branch, masked)} → ${valueText(field, v.new, branch, masked)}`);
}
