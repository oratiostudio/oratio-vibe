// What became of the changes made with each coding tool. Counted from the saved record; it reports and never ranks.
import { AGENT_NAMES } from "./agents";
import type { ModelUse, UsageFolders, UsageTotals } from "./types";

export interface ToolCount {
  /** Null: no sign of a tool, or no model named. */ tool: string | null;
  changes: number; /** With a sign that is easy to imitate. */ weak: number;
  byPull: number; wayKnown: number; passed: number; checked: number; noChecks: number; broke: number; afterKnown: number;
  reviewed: number; reviewKnown: number; spotPassed: number; spotFailed: number;
}
export interface Compared { path: string; tools: ToolCount[]; /** One for each model, its name in `tool`. */ models: ToolCount[]; severalModels: number; several: number; bots: number; readTo: number | null; /** When GitHub last answered in full; null when it never did. */ askedAt: number | null; whole: boolean; error: string | null }

export const COMPARE_PERIODS = [{ days: 30, label: "Last 30 days" }, { days: 90, label: "Last 90 days" }, { days: 365, label: "Last year" }];
/** Under this many changes a share says little. */
export const FEW = 10;

const SUMS = ["changes", "weak", "byPull", "wayKnown", "passed", "checked", "noChecks", "broke", "afterKnown", "reviewed", "reviewKnown", "spotPassed", "spotFailed"] as const;

export type By = "tool" | "model";

/** One row for each tool or model over all projects, most changes first, and what has no sign or name last. */
export function addUp(list: Compared[], by: By = "tool"): ToolCount[] {
  return sumUp(list.flatMap((c) => (by === "tool" ? c.tools : c.models)));
}

function sumUp(all: ToolCount[]): ToolCount[] {
  const by = new Map<string | null, ToolCount>();
  for (const t of all) {
    const had = by.get(t.tool);
    if (!had) by.set(t.tool, { ...t });
    else for (const k of SUMS) had[k] += t[k];
  }
  return [...by.values()].sort((a, b) => Number(a.tool === null) - Number(b.tool === null) || b.changes - a.changes || String(a.tool).localeCompare(String(b.tool)));
}

export const toolName = (tool: string | null): string => (tool === null ? "No sign of a tool" : (AGENT_NAMES as Record<string, string>)[tool] ?? "Another tool");

/** "Claude Opus 5.6" for `claude-opus-5-6`, as commits write it. Any other name stays as it is. */
export function modelLabel(id: string): string {
  const m = /claude-(?:(\d{1,2})-(?:(\d{1,2})-)?)?(opus|sonnet|haiku|fable)(?:-(\d{1,2})(?!\d))?(?:-(\d{1,2})(?!\d))?/.exec(id);
  if (!m) return id;
  const version = [m[4] ?? m[1], m[4] ? m[5] : m[2]].filter(Boolean).join(".");
  return `Claude ${m[3][0].toUpperCase()}${m[3].slice(1)}${version && ` ${version}`}`;
}

/** What the usage logs of the projects say, one entry for each project whose logs were read. */
export interface Tokens { use: ModelUse[]; read: number; /** Not allowed. */ off: number; failed: number; skippedFiles: number }

export async function readTokens(paths: string[], allowed: (path: string) => boolean, folders: (path: string) => Promise<UsageFolders>, usage: (path: string) => Promise<UsageTotals>): Promise<Tokens> {
  const out: Tokens = { use: [], read: 0, off: 0, failed: 0, skippedFiles: 0 };
  const seen = new Set<string>();
  for (const path of paths) {
    if (!allowed(path)) { out.off++; continue; }
    try {
      // two checkouts of one repository have the same folders: read once
      const key = [...(await folders(path)).folders].sort().join("\n");
      if (seen.has(key)) continue;
      const u = await usage(path);
      seen.add(key);
      out.read++;
      out.use.push(...(u.byModel ?? []));
      out.skippedFiles += u.filesSkipped;
    } catch { out.failed++; }
  }
  return out;
}

/** Tokens for each label, cache reads left out as everywhere in the app. */
export function tokensBy(use: ModelUse[]): Map<string | null, number> {
  const by = new Map<string | null, number>();
  for (const m of use) {
    const label = m.model === null ? null : modelLabel(m.model);
    by.set(label, (by.get(label) ?? 0) + m.input + m.output + m.cacheCreation);
  }
  return by;
}

/** The rows of the model table: those with landed changes, then those that only used tokens, then what names no model. */
export function modelRows(list: Compared[], tokens: Map<string | null, number>): ToolCount[] {
  const rows = addUp(list, "model");
  const none = (tool: string | null): ToolCount => ({ tool, ...(Object.fromEntries(SUMS.map((k) => [k, 0])) as Omit<ToolCount, "tool">) });
  const only = [...tokens].filter(([m, n]) => n > 0 && !rows.some((r) => r.tool === m)).sort((a, b) => b[1] - a[1]).map(([m]) => none(m));
  const all = [...rows, ...only];
  return [...all.filter((r) => r.tool !== null), ...all.filter((r) => r.tool === null)];
}

/** What the tokens leave out, or could mislead about. */
export function tokenNotes(t: Tokens): string[] {
  return [
    ...(t.off ? [`${n(t.off, "project")} ${t.off === 1 ? "has" : "have"} no tokens here: reading the usage logs is not allowed. You can allow it under Cost in a project.`] : []),
    ...(t.failed ? [`The usage logs of ${n(t.failed, "project")} could not be read.`] : []),
    ...(t.skippedFiles ? [`${n(t.skippedFiles, "log file")} ${t.skippedFiles === 1 ? "was" : "were"} skipped (too large or too many).`] : []),
    ...(t.read ? ["Tokens are what the logs of the project's folder and of the worktrees it has now say, also for work that never landed, so they are not the cost of the changes beside them. Worktrees that are gone, the lead runner's jobs and cache reads are not counted."] : []),
  ];
}

/** "18 of 20 (90%)". The share only when there are enough to say something, and a dash when nothing is known. */
export const share = (part: number, of: number): string => (of === 0 ? "—" : `${part} of ${of}${of >= FEW ? ` (${Math.round((part / of) * 100)}%)` : ""}`);

const n = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** What the numbers leave out, or could mislead about. */
export function compareNotes(list: Compared[], asked: number, now: number, by: By = "tool"): string[] {
  const rows = addUp(list, by);
  const unread = list.filter((c) => c.error || c.readTo === null).length;
  const part = list.filter((c) => !c.error && c.readTo !== null && !c.whole).length;
  const read = list.filter((c) => !c.error && c.readTo !== null);
  const old = read.filter((c) => c.askedAt !== null && c.askedAt < now - 86_400).length;
  const undated = read.filter((c) => c.askedAt === null).length;
  const sum = (k: "several" | "severalModels" | "bots") => list.reduce((s, c) => s + c[k], 0);
  const weak = rows.reduce((s, t) => s + t.weak, 0);
  return [
    ...(list.length < asked ? ["Some projects are still being read."] : []),
    ...(unread ? [`${n(unread, "project has", "projects have")} no saved record that could be read.`] : []),
    ...(part ? [`For ${n(part, "project")} a part of this period was not read.`] : []),
    ...(old ? [`For ${n(old, "project")} nothing from the last day was read. What landed since the last look may be missing.`] : []),
    ...(undated ? [`For ${n(undated, "project")} GitHub never answered in full, so newer changes may be missing.`] : []),
    ...(rows.some((t) => t.tool !== null && t.changes < FEW) ? [`Under ${FEW} changes say little about a ${by}.`] : []),
    ...(weak ? [`${n(weak, "change")} ${weak === 1 ? "has" : "have"} only a sign that is easy to imitate, such as a branch name.`] : []),
    ...(by === "model" ? ["A model is named by the commits themselves. Work without a sign of a tool is left out, and a change saved before the app kept names has none until Landed reads it again."] : []),
    ...(by === "model" && sum("severalModels") ? [`${n(sum("severalModels"), "change")} that ${sum("severalModels") === 1 ? "names" : "name"} more than one model ${sum("severalModels") === 1 ? "is" : "are"} counted under each.`] : []),
    ...(by === "tool" && sum("several") ? [`${n(sum("several"), "change")} signed by more than one tool ${sum("several") === 1 ? "is" : "are"} counted under each.`] : []),
    ...(sum("bots") ? [`${n(sum("bots"), "change")} by bots such as Dependabot, or bots without a sign of a tool, ${sum("bots") === 1 ? "is" : "are"} left out.`] : []),
  ];
}

export type Can = "yes" | "no" | "partly";
/** What this app can do with each tool. It explains why a number is there for one tool and not for another. */
export const ABILITIES: { tool: string; signs: Can; launch: Can; sessions: Can; tokens: Can; runner: Can; note: string }[] = [
  { tool: "Claude", signs: "yes", launch: "yes", sessions: "yes", tokens: "yes", runner: "yes", note: "Tokens are read per project, once you allow it. The lead runner works only while you run project-runner run." },
  { tool: "Codex", signs: "partly", launch: "yes", sessions: "no", tokens: "no", runner: "no", note: "Its signs are taken from documentation, and the lead runner refuses it because it cannot be held to a list of allowed commands." },
  { tool: "GitHub Copilot", signs: "partly", launch: "yes", sessions: "no", tokens: "no", runner: "no", note: "Its reviews and co-author lines were seen in real repositories. What it would leave on work it makes itself was not." },
  { tool: "Grok Build", signs: "partly", launch: "yes", sessions: "no", tokens: "no", runner: "no", note: "Told only by a co-author line with its name, which a user reported and xAI does not document." },
  { tool: "Antigravity", signs: "partly", launch: "yes", sessions: "no", tokens: "no", runner: "no", note: "Told only by a co-author line with its name; no sign of it is documented. Starting it follows its documentation and was not tried." },
  { tool: "Cursor, Devin, Gemini, Aider", signs: "partly", launch: "no", sessions: "no", tokens: "no", runner: "no", note: "Some of their signs are taken from documentation." },
];
export const CAN: Record<Can, { glyph: string; word: string; tone: string }> = {
  yes: { glyph: "✓", word: "Yes", tone: "ok" }, partly: { glyph: "◐", word: "Partly", tone: "warn" }, no: { glyph: "–", word: "No", tone: "idle" },
};
