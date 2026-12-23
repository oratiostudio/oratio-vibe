import { describe, expect, it } from "vitest";
import { carryClaims, compose, composedNote, followItem, GONE, recompose, rowKeys } from "./follow";
import type { Item, Project, Queue } from "./types";

/** Rows as a scan numbers them: by their place. */
const rows = (...texts: string[]): Item[] => texts.map((t, n) => {
  const rowId = /^[A-Z]+\d+/.exec(t)?.[0] ?? null;
  return { id: `i${n}`, text: t, hash: `h:${t}`, rowId, file: "R.md", line: n + 1, section: "", state: "todo", kind: "checkbox", refs: [], tag: null } as unknown as Item;
});
const queue = (items: Item[], stale: Record<string, string> = {}): Queue => ({
  ready: items.filter((i) => !stale[i.text]).map((i) => ({ id: i.id, hash: i.hash })),
  onHold: items.filter((i) => stale[i.text]).map((i) => ({ id: i.id, reason: stale[i.text], stale: true })),
});
const project = (items: Item[]) => ({ items, codeTodos: [] }) as unknown as Project;
const names = (items: Item[], ids: Iterable<string>) => [...ids].map((id) => items.find((i) => i.id === id)?.text);

describe("the item that is open", () => {
  const before = project(rows("A1 one", "two", "three"));
  const at = (after: Item[], id: string) => { const now = followItem(before, project(after), id); return now === GONE ? GONE : after.find((i) => i.id === now)?.text; };
  it("is the same row after rows are added or removed above it", () => {
    expect(at(rows("new", "A1 one", "two", "three"), "i1")).toBe("two");
    expect(at(rows("two", "three"), "i1")).toBe("two");
  });
  it("is followed through an edit, by its reference id or its place", () => {
    expect(at(rows("new", "A1 other words", "two", "three"), "i0")).toBe("A1 other words");
    expect(at(rows("A1 one", "two, edited", "three"), "i1")).toBe("two, edited");
  });
  it("never becomes another row", () => {
    expect(at(rows("A1 one", "three"), "i1")).toBe(GONE);
    expect(at(rows("two", "three"), "i0")).toBe(GONE);
    expect(followItem(project(rows("x")), before, GONE)).toBe(GONE);
  });
  it("tells equal rows apart", () => {
    const keys = rowKeys(rows("same", "same"));
    expect(keys.get("i0")).not.toBe(keys.get("i1"));
  });
});

describe("a queue being put together", () => {
  const first = rows("one", "two", "three");
  const start = compose(first, queue(first));
  const mine = { ...start, order: ["i2", "i0", "i1"], included: new Set(["i2", "i1"]), touched: true };

  it("keeps the owner's order and ticks with the rows they belong to", () => {
    const next = rows("new", "one", "two", "three");
    const c = recompose(mine, next, queue(next), true);
    expect(names(next, c.order)).toEqual(["three", "one", "two", "new"]);
    expect(names(next, c.included)).toEqual(["three", "two"]);
    expect([names(next, c.added), c.dropped]).toEqual([["new"], 0]);
    expect(composedNote(c)).toContain("1 row came");
    expect(composedNote({ ...c, included: new Set([...c.included, ...c.added]) })).toBe("");
  });
  it("takes off a ticked row that changed, and does not tick what replaced it", () => {
    const next = rows("one", "two", "three, and more");
    const c = recompose(mine, next, queue(next), true);
    expect(names(next, c.included)).toEqual(["two"]);
    expect(composedNote(c)).toBe("1 row came since this list was shown, not ticked. 1 row you had ticked changed or can no longer start, and was taken off.");
  });
  it("counts only the new rows that are still there", () => {
    const [a, b] = [rows("one", "two", "three", "four"), rows("one", "two", "three", "four, reworded")];
    const once = recompose(mine, a, queue(a), true);
    const twice = recompose(once, b, queue(b), true);
    expect(names(b, twice.added)).toEqual(["four, reworded"]);
    expect(composedNote(recompose(twice, first, queue(first), true))).toBe("");
  });
  it("does not tick a new row in a list that is on screen, touched or not", () => {
    const next = rows("one", "two", "three", "four");
    expect(names(next, recompose(start, next, queue(next), true).included)).toEqual(["one", "two", "three"]);
  });
  it("starts again only when it is out of sight and was not touched", () => {
    const next = rows("one", "two", "three", "four");
    expect(recompose(start, next, queue(next), false).included.size).toBe(4);
    expect(recompose(mine, next, queue(next), false).included.size).toBe(2);
  });
  it("keeps an old claim that was taken back only while it is the same claim", () => {
    const held = compose(first, queue(first, { two: "branch a" }));
    const taken = { ...held, order: [...held.order, "i1"], included: new Set([...held.included, "i1"]), touched: true };
    const next = rows("new", "one", "two", "three");
    expect(names(next, recompose(taken, next, queue(next, { two: "branch a" }), true).included)).toContain("two");
    const other = recompose(taken, next, queue(next, { two: "branch b" }), true);
    expect(names(next, other.included)).not.toContain("two");
    expect(other.dropped).toBe(1);
  });
  it("says nothing when nothing came or went", () => {
    expect(composedNote(recompose(mine, first, queue(first), true))).toBe("");
  });
});

it("carries only the old-claim marks of an earlier snapshot, by row", () => {
  const before = rows("one", "two");
  const now = rows("new", "one", "two");
  const scan = { items: now, queue: { ready: [{ id: "i0", hash: "" }], onHold: [{ id: "i1", reason: "blocked" }, { id: "i2", reason: "claimed" }] } };
  const q = carryClaims(scan, { items: before, queue: queue(before, { two: "old branch" }) });
  expect(q.ready).toEqual(scan.queue.ready);
  expect(q.onHold).toEqual([{ id: "i1", reason: "blocked" }, { id: "i2", reason: "old branch", stale: true }]);
});
