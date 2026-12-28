import { beforeEach, describe, expect, it, vi } from "vitest";
import launcher from "../../src-tauri/src/launch.rs?raw";
import { afterLaunch, copyOrOffer, TOOLS, toolInfo, toolName, DEFAULT_TOOL, GLOBAL_KEY, PROJECT_KEY, globalTool, isTool, projectTool, setGlobalTool, setProjectTool, toolFor } from "./tool";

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

  it("offers exactly the tools the launcher accepts, each under its own name", () => {
    const ids = [...launcher.slice(launcher.indexOf("pub fn parse(id: &str) -> Result<Tool"), launcher.indexOf("other => Err")).matchAll(/"([a-z-]+)" => Ok/g)].map((m) => m[1]);
    expect(ids).toHaveLength(6);
    expect(TOOLS.map((t) => t.id).sort()).toEqual(ids.sort());
    expect(TOOLS.map((t) => toolName(t.id))).toEqual(["Claude", "Codex", "Claude desktop", "Copilot", "Grok Build", "Antigravity"]);
    for (const t of TOOLS) {
      setProjectTool("/p", t.id);
      expect(toolInfo(toolFor("/p"))).toBe(t);
    }
    expect(toolName("from-a-newer-app")).toBe("from-a-newer-app");
  });

  it("knows which ids are tools", () => {
    expect(isTool("codex")).toBe(true);
    expect(isTool("Codex")).toBe(false);
    expect(isTool(undefined)).toBe(false);
  });
});

describe("after a launch", () => {
  const never = () => { throw new Error("copied, so nothing is left to copy"); };
  const r = (o: Partial<{ launched: boolean; pastePrompt: boolean; recordWarning: string }>) => ({ launched: true, command: "cmd", terminal: null, pastePrompt: false, prompt: "the prompt", ...o });
  it("copies the prompt for a tool that cannot be given one", async () => {
    const copied: string[] = [];
    const msg = await afterLaunch(r({ pastePrompt: true }), "Claude desktop", never, async (t) => void copied.push(t));
    expect(copied).toEqual(["the prompt"]);
    expect(msg).toContain("paste it");
  });
  it("copies the command when no terminal could start, and says nothing is copied otherwise", async () => {
    const copied: string[] = [];
    const copy = async (t: string) => void copied.push(t);
    expect(await afterLaunch(r({ launched: false }), "Claude", never, copy)).toContain("command copied");
    expect(copied).toEqual(["cmd"]);
    copied.length = 0;
    expect(await afterLaunch(r({}), "Codex", never, copy)).toBe("Started Codex in Terminal");
    expect(copied).toEqual([]);
  });
  it("tells of a copy that failed as what it is, not as a failed start", async () => {
    const refuse = async () => { throw new Error("NotAllowedError"); };
    const later = vi.fn();
    expect(await afterLaunch(r({ pastePrompt: true }), "Claude desktop", later, refuse)).toMatch(/^Opened Claude desktop .*not copied yet/);
    expect(await afterLaunch(r({ launched: false }), "Codex", later, refuse)).toContain("command not copied yet");
    expect(later.mock.calls).toEqual([[{ what: "prompt", text: "the prompt" }], [{ what: "command", text: "cmd" }]]);
  });
  it("keeps a prompt that is read late and refused, to offer it again", async () => {
    const later = vi.fn();
    expect(await copyOrOffer("prompt", Promise.resolve("task and brief"), later, async (t) => { await t; throw new Error("NotAllowedError"); })).toBe(false);
    expect(later.mock.calls).toEqual([[{ what: "prompt", text: "task and brief" }]]);
    later.mockClear();
    expect(await copyOrOffer("prompt", "x", later, async () => {})).toBe(true);
    expect(later).not.toHaveBeenCalled();
  });
  it("says that a start was not recorded, without the reason, which can name a folder", async () => {
    for (const o of [{}, { launched: false }, { pastePrompt: true }]) {
      const said = await afterLaunch(r({ ...o, recordWarning: "/home/llama: no room" }), "Codex", never, async () => {});
      expect(said).toContain("could not be added to the saved record.");
      expect(said).not.toContain("llama");
    }
  });
});
