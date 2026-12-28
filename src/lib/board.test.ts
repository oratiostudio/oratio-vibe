/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Detail } from "../components/Detail";
import { Board } from "../components/ProjectView";
import css from "../styles.css?raw";
import { focusLost, itemView, matchesQuery, neighbours, shortSection, splitId, trapIndex, worktreeText } from "./board";
import type { Item, Project, Sel, WorktreeInfo } from "./types";

const item = (id: string, text: string, o: Partial<Item> = {}): Item => ({
  id, text, state: "todo", kind: "checkbox", file: "ROADMAP.md", line: 3, section: "Roadmap › Phase two", refs: [], tag: null, hash: "h", ...o,
});
const project = (items: Item[], o: Partial<Project> = {}) => ({ path: "/r/vault", name: "vault", items, codeTodos: [], prs: [], branches: [], sources: [], manifest: { state: "absent" }, queue: { ready: [], onHold: [] }, ...o }) as unknown as Project;
const secret = item("a", "PX-03 — Feed the llama", { rowId: "PX-03", section: "Secret plan › Llama care", refs: [7] });

describe("card text", () => {
  it("tags only a clear leading id", () => {
    expect(splitId("PX-03 — Add export")).toEqual({ tag: "PX-03", rest: "Add export" });
    expect(splitId("U1: Home leads")).toEqual({ tag: "U1", rest: "Home leads" });
    expect(splitId("OQ-3 - which store?")).toEqual({ tag: "OQ-3", rest: "which store?" });
    for (const t of ["P1 — fix the crash", "Add export Q54 — soon", "Q3 planning", "UTF-8: handle it wrong".toLowerCase(), "PX-03", "PX-03 — ", "U1-based indexing"]) expect(splitId(t)).toEqual({ tag: null, rest: t });
  });
  it("shows the last section segment, and the file when there is no section", () => {
    expect(shortSection("Roadmap › Phase two")).toBe("Phase two");
    expect(itemView(item("a", "x", { section: "" }), false).short).toBe("ROADMAP.md");
  });
  it("shows only the id of a masked item", () => {
    expect(itemView(secret, true)).toEqual({ tag: "PX-03", rest: "Private item", full: "PX-03 — Private item", section: "", short: "" });
    expect(worktreeText({ path: "/r/llama-care" } as WorktreeInfo, true)).not.toContain("llama");
  });
});

describe("board search", () => {
  it("matches id, title and the whole section path, ignoring case", () => {
    for (const q of ["px-03", "LLAMA", "secret plan", "  "]) expect(matchesQuery(secret, q, false)).toBe(true);
    expect(matchesQuery(secret, "alpaca", false)).toBe(false);
    const marked = { ...secret, text: "Shed — G77", bare: "Shed" };
    expect([matchesQuery(marked, "g77", false), matchesQuery(marked, "g77", true)]).toEqual([true, false]);
  });
  it("cannot find a masked item by hidden words", () => {
    for (const q of ["llama", "secret", "roadmap"]) expect(matchesQuery(secret, q, true)).toBe(false);
    expect(matchesQuery(secret, "px-03", true)).toBe(true);
  });
  const board = (query: string, masked = false) => renderToStaticMarkup(createElement(Board, {
    p: project([secret, item("b", "Water the plants")]), sel: null, onSel: () => {}, wts: [], query, onQuery: () => {}, masked,
  }));
  it("filters the columns, counts them and offers a reset", () => {
    expect(board("")).not.toContain("Clear search");
    const html = board("llama");
    expect(html).not.toContain("Water the plants");
    expect(html).toContain("1 of 2 items match");
    expect(html).toContain('<span class="count">1 of 2</span>');
    expect(html).toContain("Clear search");
    expect(board("zebra")).toContain("No matches.");
  });
  it("renders compact cards with the full text as a tooltip", () => {
    const html = board("");
    expect(html).toContain('title="PX-03 — Feed the llama\nSecret plan › Llama care"');
    expect(html).toContain('<span class="idtag">PX-03</span>');
    expect(html).toContain("<span>Llama care</span>");
  });
  it("masks cards, tooltips and sections", () => {
    const html = board("", true);
    expect(html).not.toMatch(/llama|secret/i);
    expect(html).toContain('title="PX-03 — Private item"');
  });
});

describe("details dialog", () => {
  const p = project([secret, item("b", "Water the plants"), item("c", "Third")], {
    prs: [{ number: 7, title: "Llama PR", branch: "llama-branch", isDraft: false, url: "u", updatedAt: "", author: "" }],
    branches: [{ name: "llama-branch", isDefault: false, current: false, ahead: 1, behind: 0, lastCommitTs: 0, lastSubject: "llama commit", status: "active", pr: 7, worktree: "/w/llama" }],
  });
  const wt = { path: "/w/llama", branch: "llama-branch", isMain: false, status: "SAFE", reasons: ["llama reason"], owner: "me", dirty: 0, ahead: 0, behind: 0, lastCommitTs: 0, missing: false, ignoredFiles: [], live: null, pr: 7, prState: "open", items: ["a"], ledgerRow: "llama row" } as WorktreeInfo;
  const open = (sel: Sel, masked = false, column?: string[]) => renderToStaticMarkup(createElement(Detail, { p, useGh: false, wts: [wt], sel, onSelect: () => {}, onClose: () => {}, masked, column }));

  it("is a labelled dialog with a close button, the full text and the actions", () => {
    const html = open({ t: "item", id: "a" });
    expect(html).toMatch(/^<dialog class="detail" aria-label="Details"/);
    expect(html).toContain('aria-label="Close details"');
    expect(html).toContain("Feed the llama");
    expect(html).toContain("<li>Secret plan</li><li>Llama care</li>");
    for (const a of ["Open in VS Code", "Copy prompt", "ROADMAP.md:3"]) expect(html).toContain(a);
    expect(html).not.toContain("Previous");
  });
  it("steps within the column and stops at its ends", () => {
    const html = open({ t: "item", id: "a" }, false, ["a", "b"]);
    expect(html).toMatch(/aria-label="Previous item"[^>]*disabled=""/);
    expect(html).not.toMatch(/aria-label="Next item"[^>]*disabled=""/);
    expect(html).toContain("1 of 2");
    expect(neighbours(["a", "b", "c"], "b")).toEqual({ prev: "a", next: "c", at: 1 });
    expect(neighbours(["a"], "z")).toEqual({ prev: null, next: null, at: -1 });
  });
  it.each<Sel>([
    { t: "item", id: "a" }, { t: "pr", n: 7 }, { t: "branch", name: "llama-branch" }, { t: "worktree", path: "/w/llama" },
  ])("masks a private repository's $t details", (sel) => {
    expect(open(sel, false)).toMatch(/llama/i);
    // The prompt behind the buttons is not drawn, so nothing of the item text is on screen.
    expect(open(sel, true)).not.toMatch(/llama|secret/i);
  });
  it("takes focus back when it is outside or on a disabled control", () => {
    const at = (disabled: boolean) => ({ matches: () => disabled }) as unknown as Element;
    const inside = { contains: () => true };
    expect(focusLost(inside, at(false))).toBe(false);
    expect(focusLost(inside, at(true))).toBe(true);
    expect(focusLost({ contains: () => false }, at(false))).toBe(true);
    expect(focusLost(inside, null)).toBe(true);
  });
  it("leaves the Live and approval lanes their panel background", () => {
    expect(css).toMatch(/^\.lane \{[^}]*background: var\(--surface\)/m);
  });
  it("keeps Tab inside", () => {
    expect(trapIndex(3, 2, false)).toBe(0);
    expect(trapIndex(3, 0, true)).toBe(2);
    expect(trapIndex(3, -1, false)).toBe(0);
    expect(trapIndex(3, -1, true)).toBe(2);
    expect(trapIndex(3, 1, false)).toBeNull();
    expect(trapIndex(0, -1, false)).toBeNull();
  });
});
