import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Board } from "../components/ProjectView";
import { handedItems, itemsInLane, laneOf, leftToCheck } from "./lanes";
import type { Item, LaunchedSession, Project, State } from "./types";

const item = (id: string, text: string, state: State = "todo"): Item => ({ id, text, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: `h${id}` });
const built = item("a", "**X1 Add export.** **Built 2026-01-02** (PR 12). Left: a Windows check.", "partial");
const project = (items: Item[], onHold: { id: string; reason: string; stale?: boolean }[] = []) =>
  ({ items, prs: [], queue: { ready: [], onHold } } as unknown as Project);
const launch = (items: string[], at: string, result: LaunchedSession["result"] = "started") => ({ at, items, result } as LaunchedSession);
const now = Date.parse("2026-01-20T00:00:00Z");

describe("board columns", () => {
  it("puts a built item with something left in its own column", () => {
    expect(leftToCheck(built)).toBe("a Windows check.");
    expect(leftToCheck(item("b", "Built the frame. More to do.", "partial"))).toBeNull();
    expect(leftToCheck(item("c", "Built. Left: a look.", "done"))).toBeNull();
    expect(laneOf(built, new Map())).toBe("check");
  });
  it("shows what was handed to an agent or claimed as in progress, and lets old or failed launches lapse", () => {
    const p = project([item("a", "one"), item("b", "two"), item("c", "three"), item("d", "four"), item("e", "five", "blocked")], [
      { id: "b", reason: "claimed by open pull request #7" },
      { id: "c", reason: "claimed by branch agent/three", stale: true },
    ]);
    const handed = handedItems(p, [launch(["#ha", "#he"], "2026-01-19T10:00:00Z"), launch(["#hc"], "2026-01-19T10:00:00Z", "failed"), launch(["#hd"], "2025-12-01T00:00:00Z")], now);
    expect(itemsInLane(p, "partial", handed).map((i) => i.id)).toEqual(["a", "b"]);
    expect(itemsInLane(p, "todo", handed).map((i) => i.id)).toEqual(["c", "d"]);
    expect(laneOf(p.items[4], handed)).toBe("blocked");
    expect(handed.get("a")?.note).toBe("Sent to an agent 19 Jan");
    expect(handed.get("b")?.note).toBe("In open pull request #7");
  });
  it("leaves the items of an approved run where they are: they wait their turn", () => {
    const p = project([item("a", "one")]);
    const handed = handedItems(p, [{ ...launch(["#ha"], "2026-01-19T10:00:00Z"), from: "run" }], now);
    expect(itemsInLane(p, "todo", handed).map((i) => i.id)).toEqual(["a"]);
    expect(handed.get("a")?.note).toBe("Already in your agent run of 19 Jan");
  });
  it("draws the column only when something is in it, and keeps what is left off a masked card", () => {
    const draw = (items: Item[], masked = false) => renderToStaticMarkup(createElement(Board, { p: project(items), sel: null, onSel: () => {}, wts: [], query: "", onQuery: () => {}, masked }));
    expect(draw([item("b", "two")])).not.toContain("Needs your check");
    expect(draw([built])).toContain("Left: a Windows check.");
    expect(draw([built], true)).not.toContain("Windows");
  });
});
