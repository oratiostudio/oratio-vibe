import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { CompareTable } from "../components/ToolCompare";
import { ABILITIES, addUp, compareNotes, modelLabel, modelRows, readTokens, share, tokenNotes, tokensBy, toolName, type Compared, type ToolCount } from "./compare";
import { AmountsProvider } from "./amounts";
import { TOOLS } from "./tool";

const tool = (name: string | null, changes: number, o: Partial<ToolCount> = {}): ToolCount => ({
  tool: name, changes, weak: 0, byPull: changes, wayKnown: changes, passed: changes, checked: changes, noChecks: 0, broke: 0, afterKnown: changes, reviewed: 0, reviewKnown: changes, spotPassed: 0, spotFailed: 0, ...o,
});
const of = (path: string, tools: ToolCount[], o: Partial<Compared> = {}): Compared => ({ path, tools, models: [], severalModels: 0, several: 0, bots: 0, readTo: 1, askedAt: 1, whole: true, error: null, ...o });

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
    expect(toolName("grok")).toBe("Grok Build");
    expect(toolName("antigravity")).toBe("Antigravity");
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
  const use = (model: string | null, input: number) => ({ model, input, output: 1, cacheCreation: 1, cacheRead: 99, messages: 1 });
  it("calls a model in the logs what the commits call it", () => {
    const names = { "claude-opus-5-6": "Claude Opus 5.6", "claude-opus-5-6[1m]": "Claude Opus 5.6", "claude-sonnet-4-20250514": "Claude Sonnet 4", "claude-3-5-sonnet-20241022": "Claude Sonnet 3.5", "us.anthropic.claude-haiku-4-5-20251001-v1:0": "Claude Haiku 4.5", "gpt-5": "gpt-5" };
    for (const [id, name] of Object.entries(names)) expect(modelLabel(id)).toBe(name);
  });
  it("puts tokens beside the results of a model, and lists a model that only used tokens", () => {
    const list = [of("/a", [], { models: [tool(null, 4), tool("Claude Opus 5.6", 3)] })];
    const got = { use: [use("claude-opus-5-6", 8), use("claude-opus-5-6[1m]", 88), use("claude-haiku-5-5", 1)], read: 1, off: 1, failed: 0, skippedFiles: 0 };
    expect(modelRows(list, tokensBy(got.use)).map((r) => [r.tool, r.changes])).toEqual([["Claude Opus 5.6", 3], ["Claude Haiku 5.5", 0], [null, 4]]);
    const draw = (tokens: typeof got | null) => renderToStaticMarkup(createElement(AmountsProvider, null, createElement(CompareTable, { list, asked: 1, now: 1, by: "model", tokens })));
    expect(draw(got)).toMatch(/Claude Opus 5\.6<\/th><td>100 tokens/);
    expect(draw(got)).toContain("No model named");
    expect(draw(got)).toContain("not the cost of the changes");
    expect(draw(null)).toContain("Reading…");
    expect(tokenNotes(got)[0]).toContain("1 project has no tokens here");
  });
  it("reads only the logs that may be read, and two checkouts of one repository once", async () => {
    const asked: string[] = [];
    const t = await readTokens(["/a", "/b", "/off", "/bad"], (p) => p !== "/off",
      async (p) => ({ tool: "x", folders: p === "/a" ? ["1", "2"] : p === "/b" ? ["2", "1"] : ["3"] }),
      async (p) => { asked.push(p); if (p === "/bad") throw new Error("no"); return { input: 1, output: 1, cacheCreation: 1, cacheRead: 1, messages: 1, sessions: 1, filesSkipped: 2, byModel: [use("m", 1)] }; });
    expect(asked).toEqual(["/a", "/bad"]);
    expect(t).toEqual({ use: [use("m", 1)], read: 1, off: 1, failed: 1, skippedFiles: 2 });
  });
  it("lists as startable what the launcher offers", () => {
    const startable = ABILITIES.filter((a) => a.launch === "yes").map((a) => a.tool);
    for (const t of TOOLS) expect(startable.some((s) => t.name.startsWith(s))).toBe(true);
  });
});
