// Cost tracking is off until the owner confirms the notice, and is then enabled per project (design 3 and 4).
// Everything the app keeps about cost lives under one key prefix so "delete all cost records" cannot miss any.

import { DEFAULT_ALERT_SHARE, parseShare } from "./forecast";

export const COST_PREFIX = "pe.cost.";
const CONSENT_KEY = COST_PREFIX + "consent";
const PROJECTS_KEY = COST_PREFIX + "projects";

export type SwitchId = "handoff" | "mcpCli" | "exports" | "usageLogs";

/** Every path cost data can leave the machine by (design 3). `switch` is the control the owner gets, when the app has one. */
export const EXPOSURE_PATHS: { id: string; switch?: SwitchId; title: string; detail: string }[] = [
  { id: "ledger", title: "The run log in your repository", detail: "A session keeps its run log in the repo. With cost columns it holds spend, and it goes anywhere the repo is pushed. A public repository shows it to everyone. The app warns when the remote is public or unknown." },
  { id: "handoff", switch: "handoff", title: "The instructions file given to an AI session", detail: "Budget figures would go to the AI tool and its provider. Off: that file carries no budget." },
  { id: "mcpCli", switch: "mcpCli", title: "The MCP server and the command line", detail: "They return project data to the calling program, and so to its model provider. Off: cost fields are left out." },
  { id: "exports", switch: "exports", title: "Exported files (CSV, Markdown)", detail: "An export is an unencrypted file wherever you save it. Off: exporting cost is not offered." },
  { id: "usageLogs", switch: "usageLogs", title: "Usage logs the app can read", detail: "Nothing leaves, but the app would read files outside the project, only the folders you are shown, and only usage fields. Off: never read." },
  { id: "programLead", title: "The program lead", detail: "Off until you turn it on under Home. On your click it sends titles and counts of the projects you ticked to Anthropic. No cost figures, but an amount written in a title in an unusual way can be among them." },
  { id: "screens", title: "Screens and screenshots", detail: "Whatever is on screen goes wherever you share it." },
];

export interface Consent { confirmedAt: string; allow: Record<SwitchId, boolean> }

export const NO_SWITCHES: Record<SwitchId, boolean> = { handoff: false, mcpCli: false, exports: false, usageLogs: false };

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem" | "key" | "length">;

const readJson = <T,>(s: Store, key: string): T | null => { try { const v = s.getItem(key); return v ? (JSON.parse(v) as T) : null; } catch { return null; } };

export function loadConsent(s: Store): Consent | null {
  const c = readJson<Consent>(s, CONSENT_KEY);
  if (!c || typeof c.confirmedAt !== "string" || typeof c.allow !== "object" || c.allow === null) return null;
  // only a literal `true` counts as on
  return { confirmedAt: c.confirmedAt, allow: { handoff: c.allow.handoff === true, mcpCli: c.allow.mcpCli === true, exports: c.allow.exports === true, usageLogs: c.allow.usageLogs === true } };
}

/** The owner has read the notice and confirmed. `allow` defaults to every switch off. */
export function confirmConsent(s: Store, allow: Partial<Record<SwitchId, boolean>> = {}, now = new Date()): Consent {
  const c: Consent = { confirmedAt: now.toISOString(), allow: { ...NO_SWITCHES, ...Object.fromEntries(Object.entries(allow).map(([k, v]) => [k, v === true])) } };
  s.setItem(CONSENT_KEY, JSON.stringify(c));
  return c;
}

const enabledProjects = (s: Store): string[] => { const v = readJson<unknown>(s, PROJECTS_KEY); return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []; };

/** On only when the notice was confirmed and the owner enabled this project. */
export function projectCostOn(s: Store, path: string): boolean {
  return loadConsent(s) !== null && enabledProjects(s).includes(path);
}

/** Which exports to offer for a parsed ledger. The usage-only report (tokens and minutes) needs neither cost tracking nor the exports switch;
 *  the full report (cost column, spend, budget) needs both. The Tauri command does not check this; the interface is the gate. */
export function exportKinds(costOn: boolean, exportsAllowed: boolean): { usage: boolean; full: boolean } {
  return { usage: true, full: costOn && exportsAllowed };
}

/** Turn cost tracking on or off for one project. Turning on is refused until the notice is confirmed. */
export function setProjectCost(s: Store, path: string, on: boolean): boolean {
  if (on && !loadConsent(s)) return false;
  const rest = enabledProjects(s).filter((x) => x !== path);
  if (on || rest.length) s.setItem(PROJECTS_KEY, JSON.stringify(on ? [...rest, path] : rest)); else s.removeItem(PROJECTS_KEY);
  return true;
}

/** True when a project has cost tracking on, so anything that shows an amount must carry the "Cost data on" marker. */
export const showsAmounts = projectCostOn;

export interface Forgotten { lines: string[]; keys: number }

/** Delete every cost record the app holds, in all projects, and say what was deleted. */
export function forgetCostData(s: Store): Forgotten {
  const lines: string[] = [];
  const c = loadConsent(s);
  const projects = enabledProjects(s);
  if (c) lines.push(`the confirmed cost notice (${c.confirmedAt.slice(0, 10)}) and its switches`);
  if (projects.length) lines.push(`cost tracking turned on for ${projects.length} ${projects.length === 1 ? "project" : "projects"}`);
  const keys: string[] = [];
  for (let i = 0; i < s.length; i++) { const k = s.key(i); if (k && k.startsWith(COST_PREFIX)) keys.push(k); }
  const usage = usageProjects(s);
  if (usage.length) lines.push(`permission to read usage logs for ${usage.length} ${usage.length === 1 ? "project" : "projects"}`);
  const other = keys.filter((k) => k !== CONSENT_KEY && k !== PROJECTS_KEY && k !== USAGE_KEY);
  if (other.length) lines.push(`${other.length} other cost ${other.length === 1 ? "record" : "records"}`);
  keys.forEach((k) => s.removeItem(k));
  return { lines, keys: keys.length };
}

/** Warn when a public (or unconfirmed) repository holds a ledger with figures. A Cost (dollar) column gets the strong
 *  warning; a ledger with only tokens and/or minutes gets a shorter, softer note; neither without such columns (design 3, 9.6). */
export function exposureWarning(hasCostColumns: boolean, visibility: string | null, hasUsageColumns = false): string | null {
  if (visibility === "private" || visibility === "none") return null;
  if (visibility === "internal" && (hasCostColumns || hasUsageColumns)) {
    return `This run log holds ${hasCostColumns ? "cost figures" : "usage figures (tokens or minutes, not money)"} and the repository is internal: others in your organisation or enterprise can read them once it is pushed.`;
  }
  if (hasCostColumns) {
    return visibility === "public"
      ? "This run log holds cost figures and the repository is public: anyone can read them once it is pushed."
      : "This run log holds cost figures and the app cannot confirm the repository is private: treat it as public until you have checked.";
  }
  if (hasUsageColumns) {
    return visibility === "public"
      ? "This run log holds usage figures (tokens or minutes, not money). The repository is public, so anyone who can read the file can see them."
      : "This run log holds usage figures (tokens or minutes, not money). The app cannot confirm the repository is private.";
  }
  return null;
}

const budgetKey = (path: string) => COST_PREFIX + "budget." + path;

/** A project's budget in dollars, or null when none is set. Only a finite number above zero counts. */
export function getBudget(s: Store, path: string): number | null {
  const v = Number(s.getItem(budgetKey(path)));
  return Number.isFinite(v) && v > 0 ? v : null;
}

/** Set a project's budget; null or zero clears it. Returns false for a value that is not a usable number. */
export function setBudget(s: Store, path: string, usd: number | null): boolean {
  if (usd === null || usd === 0) { s.removeItem(budgetKey(path)); return true; }
  if (!Number.isFinite(usd) || usd < 0) return false;
  s.setItem(budgetKey(path), String(usd));
  return true;
}

// v2: the reader also covers the project's git worktree folders (design 5.2). An opt-in given before that named one folder only, so it lapses
// and the owner is shown the full list again before anything more is read.
const USAGE_KEY = COST_PREFIX + "usagelogs.v3";
/** The tool the usage-log reader supports today. Others are added in the Rust `usage::sources` list and here. */
export const USAGE_TOOL = "claude-code";

const usageProjects = (s: Store): string[] => { const v = readJson<unknown>(s, USAGE_KEY); return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []; };

/** The usage-log reader is on only when the owner opted in to reading logs for this project. It reads files outside the project, so it has
 *  its own opt-in and does not need cost tracking: tokens and minutes are usage figures, not money. */
export function usageLogsOn(s: Store, path: string): boolean {
  return usageProjects(s).includes(path);
}

/** Opt in or out of reading a tool's usage logs for one project. Needs no cost notice; if one was confirmed, its switch is recorded too. */
export function setUsageLogs(s: Store, path: string, on: boolean): boolean {
  const rest = usageProjects(s).filter((x) => x !== path);
  if (on || rest.length) s.setItem(USAGE_KEY, JSON.stringify(on ? [...rest, path] : rest)); else s.removeItem(USAGE_KEY);
  if (on) { const c = loadConsent(s); if (c) s.setItem(CONSENT_KEY, JSON.stringify({ ...c, allow: { ...c.allow, usageLogs: true } })); }
  return true;
}

const ALERT_KEY = COST_PREFIX + "alertshare";

/** Percent of budget at which a soft alert appears (1 to 100, default 80). */
export function getAlertShare(s: Store): number {
  const v = s.getItem(ALERT_KEY);
  return v === null ? DEFAULT_ALERT_SHARE : parseShare(v);
}

/** Returns false for anything that is not a whole percent from 1 to 100. */
export function setAlertShare(s: Store, pct: number): boolean {
  if (!Number.isInteger(pct) || pct < 1 || pct > 100) return false;
  if (pct === DEFAULT_ALERT_SHARE) s.removeItem(ALERT_KEY); else s.setItem(ALERT_KEY, String(pct));
  return true;
}
