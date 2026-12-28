// Item ids are places in a scan (`i12`), so an update can give a row another one. These find the same row again.
import { titleOf } from "./format";
import type { Item, Project, Queue } from "./types";

/** A name for each row that stays when rows are added or removed around it: its file and text, and which one of equal rows it is. */
export function rowKeys(items: Pick<Item, "id" | "file" | "hash">[]): Map<string, string> {
  const seen = new Map<string, number>();
  return new Map(items.map((i) => {
    const row = `${i.file}\n${i.hash}`;
    const n = seen.get(row) ?? 0;
    seen.set(row, n + 1);
    return [i.id, `${row}\n${n}`];
  }));
}

/** The id each row of `before` has in `after`, for the rows whose text is still there. */
export function sameRows(before: Item[], after: Item[]): Map<string, string> {
  const ids = new Map([...rowKeys(after)].map(([id, key]) => [key, id]));
  return new Map([...rowKeys(before)].flatMap(([id, key]) => { const now = ids.get(key); return now === undefined ? [] : [[id, now] as const]; }));
}

/** An id no item has: what is open then says that the item is gone, and does not show another one. */
export const GONE = "gone";

const rowsOf = (p: Project) => [...p.items, ...p.codeTodos];

/** Where the item that is open is now: the same row, else the row with the same reference id, else the edited row in its place. */
export function followItem(before: Project, after: Project, id: string): string {
  const [was, now] = [rowsOf(before), rowsOf(after)];
  const old = was.find((i) => i.id === id);
  if (!old) return id === GONE ? GONE : now.some((i) => i.id === id) ? id : GONE;
  const same = sameRows(was, now);
  const found = same.get(id);
  if (found) return found;
  const inFile = now.filter((i) => i.file === old.file);
  const named = old.rowId ? inFile.filter((i) => i.rowId === old.rowId) : [];
  if (named.length === 1) return named[0].id;
  // a row in its place counts as an edit of it only when it is not one that was there before
  const known = new Set(same.values());
  return (old.rowId ? undefined : inFile.find((i) => i.line === old.line && !i.rowId && !known.has(i.id))?.id) ?? GONE;
}

/** The queue as the owner is putting it together. `items` are the rows its ids belong to. */
export interface Composed {
  items: Item[]; queue: Queue; order: string[]; included: Set<string>;
  /** The owner changed the order or the ticks. */
  touched: boolean;
  /** The rows that came since it was shown, not ticked; and how many ticked ones are gone. */
  added: string[]; dropped: number;
}

export const compose = (items: Item[], queue: Queue): Composed => {
  const ready = queue.ready.map((e) => e.id);
  return { items, queue, order: ready, included: new Set(ready), touched: false, added: [], dropped: 0 };
};

const staleReasons = (q: Queue) => new Map(q.onHold.filter((h) => h.stale).map((h) => [h.id, h.reason]));

/**
 * The same order and ticks after an update. A new row goes to the end without a tick, so that nothing is approved that was
 * not looked at. Only a queue that is out of sight and was not touched starts again with everything ticked.
 */
export function recompose(c: Composed, items: Item[], queue: Queue, shown: boolean): Composed {
  if (!shown && !c.touched) return compose(items, queue);
  // a row with another title or acceptance check was not looked at either
  const [was, is] = [c.items, items].map((l) => new Map(l.map((i) => [i.id, `${titleOf(i)}\n${i.doneWhen ?? ""}`])));
  const to = new Map([...sameRows(c.items, items)].filter(([old, now]) => was.get(old) === is.get(now)));
  const ready = queue.ready.map((e) => e.id);
  const isReady = new Set(ready);
  const wasReady = new Set(c.queue.ready.map((e) => e.id));
  const [oldClaims, claims] = [staleReasons(c.queue), staleReasons(queue)];
  // an old claim that was taken back stays only while it is the same claim
  const stays = (old: string, now: string) => isReady.has(now) || (claims.has(now) && oldClaims.get(old) === claims.get(now));
  const kept = c.order.flatMap((old) => { const now = to.get(old); return now !== undefined && stays(old, now) ? [[old, now] as const] : []; });
  const have = new Set(kept.map(([, now]) => now));
  const fresh = ready.filter((id) => !have.has(id));
  const included = new Set(kept.filter(([old]) => c.included.has(old)).map(([, now]) => now));
  const came = c.added.flatMap((old) => { const now = to.get(old); return now !== undefined && have.has(now) && !included.has(now) ? [now] : []; });
  const ticked = c.order.filter((id) => c.included.has(id) && (wasReady.has(id) || oldClaims.has(id))).length;
  return {
    items, queue, included, touched: c.touched, order: [...kept.map(([, now]) => now), ...fresh],
    added: [...came, ...fresh], dropped: c.dropped + ticked - included.size,
  };
}

/**
 * The scan's queue with the old claims a worktree snapshot of an earlier scan found, for the moments until a new snapshot is
 * there. Only that mark is carried over: what is ready is what the scan says now.
 */
export function carryClaims(scan: Pick<Project, "items" | "queue">, snap: Pick<Project, "items" | "queue">): Queue {
  const to = sameRows(snap.items, scan.items);
  const stale = new Map([...staleReasons(snap.queue)].map(([id, reason]) => [to.get(id), reason]));
  return { ...scan.queue, onHold: scan.queue.onHold.map((h) => { const reason = stale.get(h.id); return reason === undefined ? h : { ...h, reason, stale: true }; }) };
}

/** What an update did to the queue, for the owner to read before approving. */
export function composedNote(c: Pick<Composed, "added" | "dropped" | "included">): string {
  const unticked = c.added.filter((id) => !c.included.has(id)).length;
  const rows = (n: number) => `${n} row${n === 1 ? "" : "s"}`;
  return [
    unticked > 0 && `${rows(unticked)} came since this list was shown, not ticked.`,
    c.dropped && `${rows(c.dropped)} you had ticked changed or can no longer start, and ${c.dropped === 1 ? "was" : "were"} taken off.`,
  ].filter(Boolean).join(" ");
}
