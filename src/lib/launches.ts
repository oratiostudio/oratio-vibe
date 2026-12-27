import { itemsText } from "./record";
// Sessions started from the app, as the permanent record keeps them.
import { toolName } from "./tool";
import type { Item, LaunchedSession, LaunchPage, TiedChange } from "./types";

export const FROM_WORD: Record<LaunchedSession["from"], string> = { run: "Approved run", item: "Work item", worktree: "Worktree", project: "Project" };

/** What the app knows of a start: it opens a window, and cannot see what happens in it. */
export function resultText(s: Pick<LaunchedSession, "result" | "tool">): string {
  const tool = s.tool ? toolName(s.tool) : "The AI tool";
  switch (s.result) {
    case "started": return `Opened ${tool}`;
    case "notStarted": return `${tool}: no terminal opened, command given to paste`;
    case "copied": return "Prompt copied, not opened by the app";
    case "failed": return `${tool} could not be started`;
    default: return "Result not known";
  }
}

export const tiedText = (c: TiedChange): string => (c.named ? "its pull request names this session" : "inferred: it names an item of this session and landed later");

export const strangersText = (n: number): string | null =>
  n === 0 ? null : `${n} landed ${n === 1 ? "change names a session" : "changes name sessions"} that this computer has no record of.`;

/** An answer that says the record could not be read: that is not an empty record. */
const unread = (p: LaunchPage) => !!p.status.warning && !p.total;

/** An older page under the newer ones. A session started meanwhile shifts the pages, so nothing is listed twice. */
export function addSessions(shown: LaunchPage, next: LaunchPage): LaunchPage {
  if (unread(next)) return { ...shown, status: { ...shown.status, warning: next.status.warning } };
  const have = new Set(shown.sessions.map((s) => s.id));
  return { ...next, sessions: [...shown.sessions, ...next.sessions.filter((s) => !have.has(s.id))] };
}

/** The list read again from the newest, until at least as many sessions as were shown are there. What was shown stays when
 *  the record cannot be read. */
export async function readSessions(page: (offset: number) => Promise<LaunchPage>, shown: LaunchPage | null): Promise<LaunchPage> {
  const want = shown?.sessions.length ?? 0;
  let all = await page(0);
  if (shown && unread(all)) return addSessions(shown, all);
  while (all.next !== null && all.sessions.length < want) {
    const had = all.sessions.length;
    const next = await page(all.next);
    if (shown && unread(next)) return addSessions(shown, next);
    all = addSessions(all, next);
    if (all.sessions.length === had) break;
  }
  return all;
}

/** How the record names a row: its id, or `#` and the hash of its text. */
export const recordId = (it: Pick<Item, "rowId" | "hash">): string => it.rowId ?? `#${it.hash}`;

/** What the record says of a running session the app started, by session id. Other tools take no id, so they never match. */
export function launchesBySession(launches: LaunchedSession[]): Map<string, LaunchedSession> {
  return new Map(launches.flatMap((l) => (l.sessionId ? [[l.sessionId, l] as const] : [])));
}

export function startedText(l: LaunchedSession): string {
  const items = itemsText(l.items);
  return `${l.runId ? "Approved run" : FROM_WORD[l.from] ?? "Started here"}${items && `: ${items}`}`;
}
