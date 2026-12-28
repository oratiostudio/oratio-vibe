import { useEffect, useState } from "react";
import { Button, Select } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { UNLOCK } from "../lib/board";
import { MCP_TOOLS, mcpToolFor, type McpSetup, type McpToolId } from "../lib/mcpSetup";
import { useTool } from "../lib/tool";
import { useCopy } from "./ui";

/** How to connect a coding tool to this app's MCP server: a command to copy. Nothing is run or written. */
export function ConnectMcp({ path, useGh, open, masked }: { path: string; useGh: boolean; open: boolean; masked: boolean }) {
  const chosen = mcpToolFor(useTool(path).tool);
  const [own, setOwn] = useState<McpToolId | null>(null);
  const tool = own ?? chosen;
  const [got, setGot] = useState<{ key: string; setup?: McpSetup; error?: string } | null>(null);
  const key = JSON.stringify([path, tool, useGh]);
  useEffect(() => {
    if (!open) return;
    let live = true;
    api.mcpSetup(path, tool, useGh).then((setup) => live && setGot({ key, setup }), (e) => live && setGot({ key, error: String(e?.message ?? e) }));
    return () => { live = false; };
  }, [open, path, tool, useGh, key]);
  // never the command of the tool that was chosen before
  const now = got?.key === key ? got : null;
  return <McpSteps tool={tool} onTool={setOwn} setup={now?.setup ?? null} error={now?.error ?? null} masked={masked} />;
}

export function McpSteps({ tool, onTool, setup, error, masked }: { tool: McpToolId; onTool: (t: McpToolId) => void; setup: McpSetup | null; error: string | null; masked: boolean }) {
  const c = useCopy();
  const info = MCP_TOOLS.find((t) => t.id === tool) ?? MCP_TOOLS[0];
  return (
    <>
      <h3 className="h2">Connect the MCP server</h3>
      <p className="muted small">
        Lets the tool ask this app for the work queue while it works. Copy the command and run it yourself in a terminal (PowerShell on Windows): the app changes no settings of another program.
        If the tool already has a server called <code>project-explorer</code>, remove that one first (Claude Code: <code>claude mcp remove project-explorer</code>), or it may keep the old command.
      </p>
      <div className="toolpick small">
        <label>Tool to connect{" "}
          <Select aria-label="Tool to connect" value={tool} onChange={(e) => onTool(e.target.value as McpToolId)}>
            {MCP_TOOLS.map((t) => <Select.Option key={t.id} value={t.id}>{t.name}</Select.Option>)}
          </Select>
        </label>
      </div>
      {error && <p className="muted small" role="alert">{masked ? "The command could not be made." : error}</p>}
      {setup && (
        <>
          {!setup.cliFound && <p className="small" role="note">⚠ <code>project-cli</code> was not found on this computer. The command holds a made-up path in its place: replace it with where your copy is. It is a separate download.</p>}
          {masked ? <p className="muted small">🔒 {UNLOCK} to read the command. Copying it still copies the real folder names.</p> : <pre className="starterbox" tabIndex={0}>{setup.command}</pre>}
          <div className="actions">
            <Button leadingVisual={CopyIcon} onClick={() => c.copy(setup.command, setup.command)}>{c.done === setup.command ? "Copied ✓" : "Copy command"}</Button>
          </div>
        </>
      )}
      <p className="muted small">{info.reads}</p>
    </>
  );
}
