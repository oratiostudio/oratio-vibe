/** A coding agent other than Claude Code seen running in a project's folders. */
export interface OtherTool { tool: string; pid: number }

/** `null`: it could not be looked for, which must not read as "none". */
export function otherToolsText(found: OtherTool[] | null): string {
  if (!found) return "Whether another tool is running could not be checked.";
  if (!found.length) return "No other coding tool was seen running here.";
  return `Also running here: ${found.map((f) => `${f.tool} (pid ${f.pid})`).join(", ")}.`;
}
