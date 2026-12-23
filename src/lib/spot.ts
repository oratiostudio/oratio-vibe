// Pure rules of the Spot checks view. What was not read is never said to be fine.
import { ATTENTION } from "./landed";
import { FLAGS } from "./live";
import { localDay } from "./record";
import type { Item, SpotFlag, SpotPick, SpotReview, SpotUnknown } from "./types";

export const SPOT_WORD = { pass: "✓ Spot check passed", fail: "✕ Spot check failed" };
export const RATES = [0, 5, 10, 20, 25, 50, 100];
/** Kept by the record, counted as the app's core counts them: whole characters, not halves of an emoji. */
export const MAX_NOTE = 2000;
export const noteTooLong = (note: string) => [...note].length > MAX_NOTE;

const UNKNOWN: Record<SpotUnknown, string> = {
  how: "How it landed was not checked", checks: "Its checks were not checked", checksPending: "Its checks were not finished",
  files: "Its changed files were not checked", filesPartial: "Its changed files were checked only in part",
  after: "Checks on the merged commit were not checked", afterPending: "Checks on the merged commit were not finished",
};
export const flagText = (f: SpotFlag | string): string => (ATTENTION as Record<string, string>)[f] ?? (FLAGS as Record<string, string>)[f] ?? f;
export const unknownText = (u: SpotUnknown | string): string => (UNKNOWN as Record<string, string>)[u] ?? u;

const changes = (n: number) => `${n} ${n === 1 ? "change" : "changes"}`;

/** The rates offered, with the one in force even if it is not a usual one. */
export const ratesWith = (rate: number) => [...new Set([...RATES, rate])].sort((a, b) => a - b);
export const rateText = (rate: number) => (rate === 0 ? "Flagged changes, no sample" : rate === 100 ? "Every change" : `Flagged changes and ${rate}% of the rest`);

/** The waiting changes under why they were picked. */
export function groups(queue: SpotPick[]): { title: string; hint: string; picks: SpotPick[]; /** Those whose files can still be read. */ unread: SpotPick[] }[] {
  const of = (why: SpotPick["why"]) => queue.filter((p) => p.why === why);
  return [
    { title: "Needs a look", hint: "Something about these was flagged.", picks: of("flagged") },
    { title: "Could not be checked in full", hint: "Something was not read, so the app cannot say whether they need a look.", picks: of("unclear") },
    { title: "Part of it was checked before", hint: "You checked commits of these before the app knew all that landed together.", picks: of("regrouped") },
    { title: "Picked by the sample", hint: "Nothing was flagged. They were picked by their commit id, so reading again never changes the pick.", picks: of("sample") },
  ].filter((g) => g.picks.length > 0).map((g) => ({ ...g, unread: g.picks.filter((p) => p.change.files === null) }));
}

/** The sentence above the list. It never says all is well about changes that were not looked at. */
export function spotHeadline(r: SpotReview, incomplete = false): string {
  if (r.queue.length) return `${changes(r.queue.length)} to check`;
  // the record could not be read in full, so an empty list means nothing
  if (incomplete || r.status.warning || r.status.truncated || r.status.damaged || r.status.unknownKinds) return "The list may be incomplete";
  return "No change is waiting for a spot check";
}

/** Why a change that already has a verdict is listed again. */
export function againText({ change, flags }: SpotPick): string {
  const said = change.verdicts ?? [];
  const own = said.filter((v) => v.sha === change.sha).at(-1);
  const newest = new Map(said.map((v) => [v.sha, v.verdict]));
  if (own && own === said.at(-1) && flags.some((f) => !own.flags.includes(f))) return "Flagged since you last checked it";
  if ([...newest].some(([sha, v]) => sha !== change.sha && v === "fail")) return "Part of it failed a spot check";
  return "Checked before all of it was known";
}

export function spotSummary(r: SpotReview): string {
  return [
    `${r.passed} passed`, `${r.failed} failed`,
    r.notPicked ? `${changes(r.notPicked)} not picked and not looked at` : "",
  ].filter(Boolean).join(" · ");
}

/** How far back "earlier changes" reaches. */
export const BACK_DAYS = 30;

/** Whether asking for earlier changes would add any days to what is covered now. */
export const canGoBack = (r: SpotReview, now = Date.now()): boolean => {
  const start = r.from ?? (r.since ? Date.parse(r.since) / 1000 : null);
  return r.on && start !== null && start > now / 1000 - (BACK_DAYS - 1) * 86_400;
};

export interface FilesRun<T> { read: Map<string, T>; failed: number; /** Why the first one that failed did. */ why: string; error: string | null; stopped: boolean }

/** Read the files of several changes, one after the other, so GitHub is not asked for everything at once. One that cannot be
 *  read is passed over, or it would block the rest each time; three in a row is taken for a cause they all share. */
export async function readFiles<T extends { state: string; note?: string | null; recordWarning?: string | null }>(
  picks: SpotPick[], ask: (pick: SpotPick) => Promise<T>, step: (n: number) => boolean,
): Promise<FilesRun<T>> {
  const run: FilesRun<T> = { read: new Map(), failed: 0, why: "", error: null, stopped: false };
  let row = 0;
  for (const [i, pick] of picks.entries()) {
    if (row === 3 || !step(i + 1)) return { ...run, stopped: true };
    try {
      const got = await ask(pick);
      if (got.recordWarning) return { ...run, error: got.recordWarning, stopped: true };
      if (got.state === "notChecked") {
        run.failed++; row++;
        run.why ||= got.note || "The changed files could not be read.";
      } else {
        run.read.set(pick.change.sha, got);
        row = 0;
      }
    } catch (e) {
      return { ...run, error: String((e as Error)?.message ?? e), stopped: true };
    }
  }
  return run;
}

export const filesRunText = (r: FilesRun<unknown>, total: number): string => [
  `Files checked for ${r.read.size} of ${total}.`,
  r.failed ? `${r.failed} could not be checked: ${r.why.replace(/\.$/, "")}.` : "",
  r.stopped ? "Stopped before the end." : "",
].filter(Boolean).join(" ");

/** Why the list is empty. Said only when everything that landed was read; `localOnly` when GitHub was not asked. */
export function emptyText(r: SpotReview, localOnly = false, now = Date.now()): string {
  if (!r.on || r.queue.length) return "";
  const day = (t: number) => localDay(new Date(t * 1000));
  const since = r.from !== null ? `since ${day(r.from)}` : r.since ? `since you switched this on (${day(Date.parse(r.since) / 1000) === localDay(new Date(now)) ? "today" : localDay(new Date(r.since))})` : "yet";
  const unasked = localOnly ? " GitHub was not asked, so this covers only the copy on this computer." : "";
  if (r.passed + r.failed + r.notPicked) return `Of what landed${since === "yet" ? "" : ` ${since}`}, nothing is left to look at.${unasked}`;
  return `${localOnly ? "No landed change was found" : "Nothing has landed"} ${since}.${unasked}${r.lastLanded === null ? "" : ` The last change landed on ${day(r.lastLanded)}.`} The next change that is flagged or picked will show here.`;
}

export function unreadText(r: SpotReview): string {
  if (!r.unread.length) return "";
  const day = (t: number) => localDay(new Date(t * 1000));
  const spans = r.unread.slice(0, 3).map(({ from, to }) => (day(from) === day(to) ? `on ${day(from)}` : `from ${day(from)} to ${day(to)}`));
  return `Changes may be missing: not everything that landed ${spans.join(", ")}${r.unread.length > 3 ? " and in other periods" : ""} was read.`;
}

/** The scanned item a recorded id stands for; a row without an id is recorded as `#` and its hash. */
export const itemOf = (items: Item[], id: string): Item | undefined => items.find((i) => (id.startsWith("#") ? `#${i.hash}` === id : i.rowId === id));
