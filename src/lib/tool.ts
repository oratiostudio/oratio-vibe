import { useSyncExternalStore } from "react";
import type { Launched } from "./types";

/** The AI tools a launch can start. The same ids are the only ones the app's launcher accepts. */
export const TOOLS = [
  { id: "claude", name: "Claude Code", short: "Claude" },
  { id: "codex", name: "Codex", short: "Codex" },
  { id: "claude-desktop", name: "Claude Code desktop (you paste the prompt)", short: "Claude desktop" },
  { id: "copilot", name: "GitHub Copilot", short: "Copilot" },
  { id: "grok", name: "Grok Build", short: "Grok Build" },
  { id: "antigravity", name: "Antigravity", short: "Antigravity" },
] as const;
export type ToolId = (typeof TOOLS)[number]["id"];

export const DEFAULT_TOOL: ToolId = "claude";
/** Display preferences, not cost data, so they are outside the cost prefix and survive "delete every cost record". */
export const GLOBAL_KEY = "pe.ui.tool";
export const PROJECT_KEY = "pe.ui.toolByProject";
const EVENT = "pe-tool-changed";

export const isTool = (v: unknown): v is ToolId => TOOLS.some((t) => t.id === v);

function read(key: string): string | null { try { return localStorage.getItem(key); } catch { return null; } }
function write(key: string, v: string) { try { localStorage.setItem(key, v); } catch { /* the choice just does not persist */ } window.dispatchEvent(new Event(EVENT)); }

export function globalTool(): ToolId {
  const v = read(GLOBAL_KEY);
  return isTool(v) ? v : DEFAULT_TOOL;
}

function projectMap(): Record<string, ToolId> {
  try {
    const m = JSON.parse(read(PROJECT_KEY) ?? "{}");
    if (!m || typeof m !== "object" || Array.isArray(m)) return {};
    return Object.fromEntries(Object.entries(m).filter(([, v]) => isTool(v))) as Record<string, ToolId>;
  } catch { return {}; }
}

/** The project's own choice, if it has one. */
export const projectTool = (path: string): ToolId | null => projectMap()[path] ?? null;

/** The tool a launch for this project uses: its own choice, else the global one, else Claude Code. */
export const toolFor = (path: string): ToolId => projectTool(path) ?? globalTool();

export const setGlobalTool = (t: ToolId) => write(GLOBAL_KEY, t);
export function setProjectTool(path: string, t: ToolId | null) {
  const m = projectMap();
  if (t) m[path] = t; else delete m[path];
  write(PROJECT_KEY, JSON.stringify(m));
}

export const toolInfo = (id: ToolId) => TOOLS.find((t) => t.id === id) ?? TOOLS[0];

const subscribe = (cb: () => void) => {
  window.addEventListener(EVENT, cb);
  window.addEventListener("storage", cb);
  return () => { window.removeEventListener(EVENT, cb); window.removeEventListener("storage", cb); };
};

/** Re-renders when either setting changes, in this window or another. */
export function useTool(path: string) {
  const read = () => `${globalTool()}|${projectTool(path) ?? ""}`;
  const key = useSyncExternalStore(subscribe, read, read);
  const [g, pr] = key.split("|");
  const global = g as ToolId;
  const own = (pr || null) as ToolId | null;
  return { tool: own ?? global, global, own, info: toolInfo(own ?? global) };
}

/** A tool by the name in the record, which can be one this version does not know. */
export const toolName = (id: string): string => TOOLS.find((t) => t.id === id)?.short ?? id;

const UNSAVED = " It could not be added to the saved record.";

/** A text that could not be copied when it was made. It holds the start's own id, so it is offered again as it is. */
export interface ToCopy { what: string; text: string }

/** Copies a text, or, where a webview refuses because the click is a while past, hands it to `later` to be offered again. False when refused. */
export async function copyOrOffer(what: string, text: string | Promise<string>, later: (u: ToCopy) => void, copy: (t: string | Promise<string>) => Promise<void>): Promise<boolean> {
  try { await copy(text); return true; } catch { later({ what, text: await text }); return false; }
}

/** What to tell the owner after a launch. A tool that cannot take a prompt from outside gets it on the clipboard to paste:
 *  the prompt the app made, which asks for the session's line in the pull request. */
export async function afterLaunch(r: Launched, short: string, later: (u: ToCopy) => void, copy: (t: string) => Promise<void> = (t) => navigator.clipboard.writeText(t)): Promise<string> {
  const unsaved = r.recordWarning ? UNSAVED : "";
  // a webview may refuse to copy a while after the click: the start stands, and must not look as if it failed
  const copied = (what: string, text: string) => copyOrOffer(what, text, later, async (t) => copy(await t));
  if (r.pastePrompt) {
    return `Opened ${short} on the project. ${await copied("prompt", r.prompt) ? "The prompt is copied: paste it in the new session." : "The prompt is not copied yet."}${unsaved}`;
  }
  if (!r.launched) {
    return `Launching isn't supported here: command ${await copied("command", r.command) ? "copied" : "not copied yet"}${unsaved && `.${unsaved}`}`;
  }
  return `Started ${short} in Terminal${unsaved && `.${unsaved}`}`;
}
