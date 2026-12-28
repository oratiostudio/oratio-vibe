import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { Detail } from "../components/Detail";
import { Board } from "../components/ProjectView";
import { itemView } from "./board";
import { checkedLines, checkText, itemsProblem, waitingLines } from "./editItems";
import { buildApproval, changedSince, queueKey } from "./run";
import { compose, recompose } from "./follow";
import { taskPrompt, titleOf } from "./format";
import { needsYou, priorityOf } from "./org";
import type { Item, Project, RunRecord } from "./types";

const item = (id: string, text: string, line: number, more = {}) => ({ id, text, rowId: null, state: "todo", kind: "checkbox", file: "ROADMAP.md", line, section: "", refs: [], tag: null, hash: id, ...more });
const p = {
  path: "/r/app", name: "app", gh: "ok", remote: null, sources: [], codeTodos: [], prs: [], branches: [], queue: { ready: [], onHold: [] },
  items: [item("i0", "Feed it (done when: the llama (all of it) eats)", 3, { bare: "Feed it", doneWhen: "the llama (all of it) eats" }), item("i1", "Walk it", 4)],
} as unknown as Project;
const render = <P extends object>(c: FunctionComponent<P>, props: P) => renderToStaticMarkup(createElement(c, props));
const times = (s: string, word: string) => s.split(word).length - 1;

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

describe("an item's acceptance check", () => {
  const board = (masked: boolean) => render(Board, { p, sel: null, onSel: () => {}, wts: [], query: "", onQuery: () => {}, masked });
  const page = (id: string, masked: boolean) => render(Detail, { p, useGh: false, wts: [], sel: { t: "item", id }, onSelect: () => {}, onClose: () => {}, masked });

  it("is not in a title", () => {
    expect(titleOf(p.items[0])).toBe("Feed it");
    expect(titleOf(p.items[1])).toBe("Walk it");
    expect(itemView(p.items[0], false).full).toBe("Feed it");
  });
  it("shows on the card once, and not at all where there is none or text is hidden", () => {
    const html = board(false);
    expect(html).toContain("Done when: the llama (all of it) eats");
    expect(html).not.toContain("(done when:");
    expect(times(html, "Done when:")).toBe(1);
    expect(board(true)).not.toMatch(/llama|Done when/i);
  });
  it("shows on the item's page, which says when none is written down", () => {
    expect(page("i0", false)).toContain("Done when: the llama (all of it) eats");
    expect(page("i0", false)).not.toContain("(done when:");
    expect(page("i1", false)).toContain("No acceptance check is written down.");
    expect(page("i0", true)).not.toMatch(/llama|Done when|acceptance check/i);
  });
  it("is asked for in the item's prompt, which has only the title: the app adds the check", () => {
    const asked = taskPrompt(p, p.items[0]);
    expect(asked).not.toMatch(/llama|done when: the/);
    expect(asked).toContain('"Feed it" (ROADMAP.md:3)');
    // the same words for every row: nothing is said to be missing where none is looked for, as in a GitHub issue
    expect(asked).toContain('a part named "Done when": the item\'s acceptance check, or the check you used where it has none, and how you tried it');
    expect(taskPrompt(p, { ...p.items[1], kind: "issue" } as Item)).not.toMatch(/no acceptance check|written down/i);
  });
  it("is sent with an approval as it was shown, and a held row is sent by its title", () => {
    const q = { ...p, items: [...p.items, { ...p.items[0], id: "i2", state: "blocked" }], queue: { ready: [{ id: "i0", hash: "i0" }], onHold: [{ id: "i2", reason: "marked blocked" }] } } as Project;
    const sent = buildApproval(q, ["i0"], new Set(["i0"]));
    expect(sent.items[0]).toMatchObject({ text: p.items[0].text, bare: "Feed it", doneWhen: "the llama (all of it) eats" });
    expect(sent.onHold).toEqual([{ id: "i2", text: "Feed it", reason: "marked blocked" }]);
  });
  it("takes the tick off a queued row when it changes", () => {
    const queue = { ready: [{ id: "i0", hash: "i0" }, { id: "i1", hash: "i1" }], onHold: [] };
    const now = [{ ...p.items[0], doneWhen: "another" }, p.items[1]];
    const c = recompose(compose(p.items, queue), now, queue, true);
    expect([...c.included]).toEqual(["i1"]);
    expect(c.dropped).toBe(1);
    expect(queueKey({ items: now }, queue.ready)).not.toBe(queueKey(p, queue.ready));
  });
  it("counts as a change of an approved row, but not for a run saved without one", () => {
    const since = (doneWhen?: string) => changedSince(p, { items: [{ ...p.items[0], doneWhen }] } as unknown as RunRecord).length;
    expect([since("the llama (all of it) eats"), since("it runs"), since()]).toEqual([0, 1, 0]);
  });
  it("is not what the row says of itself", () => {
    const it = { ...p.items[0], text: "Ship (done when: no P0 is open)", bare: "Ship", rowId: null };
    const own = { ...p, items: [it], queue: { ready: [], onHold: [{ id: "i0", reason: "needs a person" }] } } as unknown as Project;
    expect(priorityOf(titleOf(it))).toBeUndefined();
    expect(needsYou([own])[0]).toMatchObject({ text: "Ship", priority: undefined });
  });
  it("is written once, and closed", () => {
    expect(itemsProblem(waitingLines(["Export (done when: the file opens"], ["Shed"]))).toContain("not closed");
    expect(itemsProblem(checkedLines(["Export (done when: it (all) opens)"], "it prints"))).toContain("one acceptance check");
    expect(itemsProblem(checkedLines(waitingLines(["Export"], ["Shed"]), "it (all) `f(` opens"))).toBeNull();
    expect(itemsProblem(["Say `(done when: x` in the guide (done when: `f(` works)"])).toBeNull();
    // as in `done_when.rs`, a span ends at as many backticks as it began with
    expect(itemsProblem(["Document ``(done when: ` x)`` in the guide"])).toBeNull();
    expect(itemsProblem(["Document ``(done when: x` in the guide"])).toContain("not closed");
    expect(itemsProblem(["A ` tick (done when: x)", "`a` (done when: x) `b` (done when: y)"])).toContain("one acceptance check");
  });
  it("lets no other title pass for the one that was shown", () => {
    const now = [{ ...p.items[0], bare: "Sell it" }, p.items[1]];
    const queue = { ready: [{ id: "i0", hash: "i0" }], onHold: [] };
    expect(recompose(compose(p.items, queue), now, queue, true).included.size).toBe(0);
    expect(queueKey({ items: now }, queue.ready)).not.toBe(queueKey(p, queue.ready));
    const open = [{ ...p.items[0], doneWhen: undefined }];
    expect(queueKey({ items: [{ ...open[0], bare: "Sell it" }] }, queue.ready)).not.toBe(queueKey({ items: open }, queue.ready));
    expect(changedSince({ ...p, items: now }, { items: [p.items[0]] } as unknown as RunRecord)).toHaveLength(1);
  });
  it("can be written for one new item, whole whatever is in it", () => {
    expect(checkText("a) b (c\nd `e`")).toBe("a] b [c d 'e'");
    expect(checkText("f(x) | g")).toBe("f(x) | g");
    expect(checkedLines(["One"], "  it runs ")).toEqual(["One (done when: it runs)"]);
    expect(checkedLines(["One"], " ")).toEqual(["One"]);
    expect(checkedLines(["One", "Two"], "it runs")).toEqual(["One", "Two"]);
  });
});
