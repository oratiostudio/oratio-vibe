import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { CompareTable } from "../components/ToolCompare";
import { ABILITIES, addUp, compareNotes, share, toolName, type Compared, type ToolCount } from "./compare";
import { TOOLS } from "./tool";

const tool = (name: string | null, changes: number, o: Partial<ToolCount> = {}): ToolCount => ({
  tool: name, changes, weak: 0, byPull: changes, wayKnown: changes, passed: changes, checked: changes, noChecks: 0, broke: 0, afterKnown: changes, reviewed: 0, reviewKnown: changes, spotPassed: 0, spotFailed: 0, ...o,
});
const of = (path: string, tools: ToolCount[], o: Partial<Compared> = {}): Compared => ({ path, tools, several: 0, bots: 0, readTo: 1, askedAt: 1, whole: true, error: null, ...o });

describe("comparing the tools", () => {
  it("adds up the projects, most changes first and no sign last", () => {
    const rows = addUp([of("/a", [tool(null, 90), tool("codex", 2)]), of("/b", [tool("claude", 12, { broke: 1 }), tool("codex", 3)])]);
    expect(rows.map((r) => [r.tool, r.changes])).toEqual([["claude", 12], ["codex", 5], [null, 90]]);
    expect(rows[0].broke).toBe(1);
  });
  it("does not change what it was given", () => {
    const list = [of("/a", [tool("claude", 1)]), of("/b", [tool("claude", 2)])];
    addUp(list); addUp(list);
    expect(addUp(list)[0].changes).toBe(3);
  });
  it("gives a share only with enough changes, and none for what is not known", () => {
    expect(share(18, 20)).toBe("18 of 20 (90%)");
    expect(share(3, 4)).toBe("3 of 4");
    expect(share(0, 0)).toBe("—");
  });
  it("never calls work without a sign a person's", () => {
    expect(toolName(null)).toBe("No sign of a tool");
    expect(toolName("claude")).toBe("Claude");
    expect(toolName("<b>new")).toBe("Another tool");
  });
  it("says what the numbers leave out", () => {
    const notes = compareNotes([of("/a", [tool("claude", 3, { weak: 1 })], { several: 1, bots: 2, whole: false }), of("/b", [], { readTo: null })], 3, 1).join("\n");
    for (const part of ["still being read", "1 project has no saved record", "a part of this period", "Under 10 changes", "easy to imitate", "counted under each", "2 changes by bots"]) expect(notes).toContain(part);
    expect(compareNotes([of("/a", [tool("claude", 20)])], 1, 1)).toEqual([]);
    expect(compareNotes([of("/a", [tool("claude", 20)])], 1, 90_000)).toEqual(["For 1 project nothing from the last day was read. What landed since the last look may be missing."]);
    // read from git alone: when is not kept
    expect(compareNotes([of("/a", [tool("claude", 20)], { askedAt: null })], 1, 90_000).join()).toContain("never answered in full");
  });
  it("draws the table, and says when there is nothing", () => {
    const html = renderToStaticMarkup(createElement(CompareTable, { list: [of("/a", [tool("claude", 20, { passed: 18, noChecks: 1, spotPassed: 2 })])], asked: 1, now: 1 }));
    expect(html).toContain("18 of 20 (90%), 1 without checks");
    expect(html).toContain("2 passed, 0 failed");
    expect(html).toContain("not a ranking");
    expect(renderToStaticMarkup(createElement(CompareTable, { list: [], asked: 0, now: 1 }))).toContain("No saved change");
  });
  it("lists as startable what the launcher offers", () => {
    const startable = ABILITIES.filter((a) => a.launch === "yes").map((a) => a.tool);
    for (const t of TOOLS) expect(startable.some((s) => t.name.startsWith(s))).toBe(true);
  });
});
