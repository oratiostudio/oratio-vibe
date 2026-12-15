import { beforeEach, describe, expect, it, vi } from "vitest";
import { afterLaunch, DEFAULT_TOOL, GLOBAL_KEY, PROJECT_KEY, globalTool, isTool, projectTool, setGlobalTool, setProjectTool, toolFor } from "./tool";

/** A Map-backed stand-in for the browser's storage and window, since the tests run in Node. */
beforeEach(() => {
  const m = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k), clear: () => m.clear() });
  vi.stubGlobal("window", new EventTarget());
});

describe("AI tool choice", () => {
  it("defaults to Claude Code", () => {
    expect(DEFAULT_TOOL).toBe("claude");
    expect(toolFor("/p")).toBe("claude");
  });

  it("uses the global choice, and a project's own choice over it", () => {
    setGlobalTool("codex");
    expect(toolFor("/p")).toBe("codex");
    setProjectTool("/p", "claude");
    expect(toolFor("/p")).toBe("claude");
    expect(toolFor("/other")).toBe("codex");
    setProjectTool("/p", null);
    expect(projectTool("/p")).toBeNull();
    expect(toolFor("/p")).toBe("codex");
  });

  it("ignores stored values that are not a known tool", () => {
    localStorage.setItem(GLOBAL_KEY, "rm -rf ~");
    localStorage.setItem(PROJECT_KEY, JSON.stringify({ "/p": "sh", "/q": "codex" }));
    expect(globalTool()).toBe("claude");
    expect(toolFor("/p")).toBe("claude");
    expect(toolFor("/q")).toBe("codex");
    localStorage.setItem(PROJECT_KEY, "not json");
    expect(toolFor("/q")).toBe("claude");
    localStorage.setItem(PROJECT_KEY, "[1]");
    expect(toolFor("/q")).toBe("claude");
  });

  it("knows which ids are tools", () => {
    expect(isTool("codex")).toBe(true);
    expect(isTool("Codex")).toBe(false);
    expect(isTool(undefined)).toBe(false);
  });
});

describe("after a launch", () => {
  const r = (o: Partial<{ launched: boolean; pastePrompt: boolean }>) => ({ launched: true, command: "cmd", terminal: null, pastePrompt: false, ...o });
  it("copies the prompt for a tool that cannot be given one", async () => {
    const copied: string[] = [];
    const msg = await afterLaunch(r({ pastePrompt: true }), "the prompt", "Claude desktop", async (t) => void copied.push(t));
    expect(copied).toEqual(["the prompt"]);
    expect(msg).toContain("paste it");
  });
  it("copies the command when no terminal could start, and says nothing is copied otherwise", async () => {
    const copied: string[] = [];
    const copy = async (t: string) => void copied.push(t);
    expect(await afterLaunch(r({ launched: false }), "p", "Claude", copy)).toContain("command copied");
    expect(copied).toEqual(["cmd"]);
    copied.length = 0;
    expect(await afterLaunch(r({}), "p", "Codex", copy)).toBe("Started Codex in Terminal");
    expect(copied).toEqual([]);
  });
});
