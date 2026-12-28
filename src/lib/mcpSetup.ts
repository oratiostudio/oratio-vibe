import type { ToolId } from "./tool";

/** The command that adds the MCP server to a tool, made by the app for this computer's shell. */
export interface McpSetup { command: string; /** False: `project-cli` was not found, so the command holds a made-up path. */ cliFound: boolean }

/** The tools that can be connected, and how each reads AGENTS.md. Claude Code's desktop app has the settings of Claude Code. */
export const MCP_TOOLS: { id: Exclude<ToolId, "claude-desktop">; name: string; reads: string }[] = [
  { id: "claude", name: "Claude Code", reads: "Claude Code reads CLAUDE.md. To have it follow AGENTS.md too, keep a CLAUDE.md in the project with the line @AGENTS.md." },
  { id: "codex", name: "Codex", reads: "Codex reads AGENTS.md in the project by itself." },
  { id: "copilot", name: "GitHub Copilot", reads: "Copilot reads AGENTS.md in the project by itself." },
  { id: "grok", name: "Grok Build", reads: "Grok Build reads AGENTS.md in the project by itself." },
  { id: "antigravity", name: "Antigravity", reads: "Antigravity reads AGENTS.md in the project by itself, as its documentation says. This app has not been tried with it." },
];
export type McpToolId = (typeof MCP_TOOLS)[number]["id"];

/** The entry for the tool that a project's sessions start with. */
export const mcpToolFor = (tool: ToolId): McpToolId => (tool === "claude-desktop" ? "claude" : tool);
