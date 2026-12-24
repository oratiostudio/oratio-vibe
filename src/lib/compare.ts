// What became of the changes made with each coding tool. Counted from the saved record; it reports and never ranks.
import { AGENT_NAMES } from "./agents";

export interface ToolCount {
  /** Null: no sign of a tool. */ tool: string | null;
  changes: number; /** With a sign that is easy to imitate. */ weak: number;
  byPull: number; wayKnown: number; passed: number; checked: number; noChecks: number; broke: number; afterKnown: number;
  reviewed: number; reviewKnown: number; spotPassed: number; spotFailed: number;
}
export interface Compared { path: string; tools: ToolCount[]; several: number; bots: number; readTo: number | null; /** When GitHub last answered in full; null when it never did. */ askedAt: number | null; whole: boolean; error: string | null }

export const COMPARE_PERIODS = [{ days: 30, label: "Last 30 days" }, { days: 90, label: "Last 90 days" }, { days: 365, label: "Last year" }];
/** Under this many changes a share says little. */
export const FEW = 10;

const SUMS = ["changes", "weak", "byPull", "wayKnown", "passed", "checked", "noChecks", "broke", "afterKnown", "reviewed", "reviewKnown", "spotPassed", "spotFailed"] as const;

/** One row for each tool over all projects, most changes first, and what has no sign last. */
export function addUp(list: Compared[]): ToolCount[] {
  const by = new Map<string | null, ToolCount>();
  for (const t of list.flatMap((c) => c.tools)) {
    const had = by.get(t.tool);
    if (!had) by.set(t.tool, { ...t });
    else for (const k of SUMS) had[k] += t[k];
  }
  return [...by.values()].sort((a, b) => Number(a.tool === null) - Number(b.tool === null) || b.changes - a.changes || String(a.tool).localeCompare(String(b.tool)));
}

export const toolName = (tool: string | null): string => (tool === null ? "No sign of a tool" : (AGENT_NAMES as Record<string, string>)[tool] ?? "Another tool");

/** "18 of 20 (90%)". The share only when there are enough to say something, and a dash when nothing is known. */
export const share = (part: number, of: number): string => (of === 0 ? "—" : `${part} of ${of}${of >= FEW ? ` (${Math.round((part / of) * 100)}%)` : ""}`);

const n = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** What the numbers leave out, or could mislead about. */
export function compareNotes(list: Compared[], asked: number, now: number): string[] {
  const rows = addUp(list);
  const unread = list.filter((c) => c.error || c.readTo === null).length;
  const part = list.filter((c) => !c.error && c.readTo !== null && !c.whole).length;
  const read = list.filter((c) => !c.error && c.readTo !== null);
  const old = read.filter((c) => c.askedAt !== null && c.askedAt < now - 86_400).length;
  const undated = read.filter((c) => c.askedAt === null).length;
  const sum = (k: "several" | "bots") => list.reduce((s, c) => s + c[k], 0);
  const weak = rows.reduce((s, t) => s + t.weak, 0);
  return [
    ...(list.length < asked ? ["Some projects are still being read."] : []),
    ...(unread ? [`${n(unread, "project has", "projects have")} no saved record that could be read.`] : []),
    ...(part ? [`For ${n(part, "project")} a part of this period was not read.`] : []),
    ...(old ? [`For ${n(old, "project")} nothing from the last day was read. What landed since the last look may be missing.`] : []),
    ...(undated ? [`For ${n(undated, "project")} GitHub never answered in full, so newer changes may be missing.`] : []),
    ...(rows.some((t) => t.tool !== null && t.changes < FEW) ? [`Under ${FEW} changes say little about a tool.`] : []),
    ...(weak ? [`${n(weak, "change")} ${weak === 1 ? "has" : "have"} only a sign that is easy to imitate, such as a branch name.`] : []),
    ...(sum("several") ? [`${n(sum("several"), "change")} signed by more than one tool ${sum("several") === 1 ? "is" : "are"} counted under each.`] : []),
    ...(sum("bots") ? [`${n(sum("bots"), "change")} by bots such as Dependabot, or bots without a sign of a tool, ${sum("bots") === 1 ? "is" : "are"} left out.`] : []),
  ];
}

export type Can = "yes" | "no" | "partly";
/** What this app can do with each tool. It explains why a number is there for one tool and not for another. */
export const ABILITIES: { tool: string; signs: Can; launch: Can; sessions: Can; tokens: Can; runner: Can; note: string }[] = [
  { tool: "Claude", signs: "yes", launch: "yes", sessions: "yes", tokens: "yes", runner: "yes", note: "Tokens are read per project, once you allow it. Nothing starts the lead runner's jobs yet." },
  { tool: "Codex", signs: "partly", launch: "yes", sessions: "no", tokens: "no", runner: "no", note: "Its signs are taken from documentation, and the lead runner refuses it because it cannot be held to a list of allowed commands." },
  { tool: "Copilot, Cursor, Devin, Gemini, Aider", signs: "partly", launch: "no", sessions: "no", tokens: "no", runner: "no", note: "Some of their signs are taken from documentation." },
];
export const CAN: Record<Can, { glyph: string; word: string; tone: string }> = {
  yes: { glyph: "✓", word: "Yes", tone: "ok" }, partly: { glyph: "◐", word: "Partly", tone: "warn" }, no: { glyph: "–", word: "No", tone: "idle" },
};
