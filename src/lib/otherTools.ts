/** A coding agent other than Claude Code seen running in a project's folders. */
export interface OtherTool { tool: string; pid: number }

/** `null`: it could not be looked for, which must not read as "none". */
export function otherToolsText(found: OtherTool[] | null): string {
  if (!found) return "Whether another tool is running could not be checked.";
  if (!found.length) return "No other coding tool was seen running here.";
  // one tool often runs as a parent and a child process
  const pids = new Map<string, number[]>();
  for (const f of found) pids.set(f.tool, [...(pids.get(f.tool) ?? []), f.pid]);
  return `Also running here: ${[...pids].map(([tool, p]) => `${tool} (${p.length > 1 ? "pids" : "pid"} ${p.join(", ")})`).join(", ")}.`;
}
