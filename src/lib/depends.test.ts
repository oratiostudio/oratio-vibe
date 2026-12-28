import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Detail } from "../components/Detail";
import { WaitFor } from "../components/EditItems";
import { PanelBody } from "../components/StepPanel";
import { moreText, names, unblocks, waitsFor } from "./depends";
import { itemsProblem, waitingLines } from "./editItems";
import { carryClaims } from "./follow";
import { pieceView, type Piece } from "./graph";
import { applyHolds } from "./programme";
import type { Item, Project } from "./types";

const item = (id: string, text: string, rowId: string | null = null): Item => ({ id, text, rowId, state: "todo", kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: id });
const p = {
  path: "/r/farm", name: "farm", items: [item("a", "Buy a llama"), item("b", "Q2 — Build the pen", "Q2"), item("c", "Brush the llama"), item("d", "Rest")],
  codeTodos: [], prs: [], branches: [], sources: [], manifest: { state: "absent" }, git: true, gh: "ok", defaultBranch: "main",
  queue: { ready: [], onHold: [], waits: { c: ["a", "b"], b: ["a"], x: ["d"] } },
} as unknown as Project;
const detail = (id: string, masked = false) => renderToStaticMarkup(createElement(Detail, { p, useGh: false, wts: [], sel: { t: "item", id }, onSelect: () => {}, onClose: () => {}, masked }));

describe("what waits for what", () => {
  it("reads both ways from the queue, and leaves out an item that is gone", () => {
    expect(waitsFor(p, "c").map((i) => i.id)).toEqual(["a", "b"]);
    expect(unblocks(p, "a").map((x) => [x.item.id, x.more])).toEqual([["c", 1], ["b", 0]]);
    expect([waitsFor(p, "a"), unblocks(p, "d"), waitsFor({ ...p, queue: { ready: [], onHold: [] } }, "c")]).toEqual([[], [], []]);
    expect([0, 1, 2].map(moreText)).toEqual(["", "also waits for 1 other", "also waits for 2 others"]);
  });
  it("stays known when the queue is put together again", () => {
    expect(applyHolds(p, [{ id: "a", reason: "depends on shop: Hay" }]).queue.waits).toEqual(p.queue.waits);
    expect(carryClaims(p, p).waits).toEqual(p.queue.waits);
  });
  it("names two and counts the rest, and only counts when masked", () => {
    expect(names(p.items, false)).toBe("Buy a llama, Q2 and 2 more");
    expect(names([item("l", "x".repeat(60))], false)).toBe(`${"x".repeat(40)}…`);
    expect([names(p.items, true), names([p.items[0]], true)]).toEqual(["4 items", "1 item"]);
  });
  it("shows both lists on the item, as links, and none where there is nothing", () => {
    expect(detail("c")).toMatch(/Waits for<\/h3><ul><li><button[^>]*>Buy a llama<\/button><\/li><li><button[^>]*>Q2 — Build the pen/);
    expect(detail("a")).toMatch(/Finishing this unblocks<\/h3>[^]*Brush the llama<\/button><span[^>]*> \(also waits for 1 other\)[^]*Build the pen<\/button><\/li>/);
    expect(detail("d")).not.toMatch(/Waits for|unblocks/);
    expect(detail("c", true)).toContain("Waits for");
    expect(detail("c", true) + detail("a", true)).not.toMatch(/llama|the pen/);
  });
  it("says it on the card and in the panel of the graph", () => {
    const row = { from: "row", state: "todo", waits: true, reason: null, place: "approve", by: null } as Piece["signs"][number];
    const x: Piece = { key: "k", itemId: "b", place: "approve", signs: [row] };
    const lines = (masked: boolean) => pieceView(p, x, masked).lines.map((l) => `${l.what}: ${l.word}`);
    expect(lines(false)).toEqual(["Task list: waits for Buy a llama", "Unblocks: Brush the llama"]);
    expect(lines(true)).toEqual(["Task list: waits for 1 item", "Unblocks: 1 item"]);
    const said = (reason: string) => pieceView(p, { ...x, signs: [{ ...row, reason } as Piece["signs"][number]] }, false).lines[0].word;
    expect([said("depends on a held item: Buy a llama"), said("depends on shop: Hay")]).toEqual(["waits for Buy a llama", "depends on shop: Hay"]);
    const html = renderToStaticMarkup(createElement(PanelBody, { panel: { t: "piece", key: "k" }, p, graph: { pieces: [x], held: 0, oldBranches: 0 }, live: undefined, masked: false, onOpen: () => {} }));
    expect(html).toMatch(/Waits for<\/h3>[^]*Buy a llama[^]*Finishing this unblocks<\/h3>[^]*Brush the llama/);
  });
});

describe("new items that wait", () => {
  it("says it at the end of every line", () => {
    expect(waitingLines(["Hang a lamp.", "Paint"], ["Q2 Build", "Buy a llama"])).toEqual(["Hang a lamp, depends on Q2 Build, and after Buy a llama", "Paint, depends on Q2 Build, and after Buy a llama"]);
    expect(waitingLines(["Paint."], [])).toEqual(["Paint."]);
    expect(itemsProblem(waitingLines(["x".repeat(290)], ["Buy a llama"]))).toContain("longer than 300");
  });
  it("offers what is not picked yet, and lists what is", () => {
    const before = [{ text: "Buy a llama: brown", name: "Buy a llama" }, { text: "Q2 — Build the pen", name: "Q2 — Build the pen" }];
    const html = renderToStaticMarkup(createElement(WaitFor, { before, names: ["Buy a llama"], onNames: () => {} }));
    expect([...html.matchAll(/<option[^>]*value="([^"]*)"/g)].map((m) => m[1])).toEqual(["", "Q2 — Build the pen"]);
    expect(html).toMatch(/<li><span>Buy a llama<\/span>[^]*aria-label="Remove Buy a llama"/);
  });
});
