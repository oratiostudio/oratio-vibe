import { withoutCheck } from "./format";
import type { Counts, Item, Project, RepoLink, Visibility } from "./types";

/** A repository read through gh, not checked out. Its `path` is not a folder. */
export const isRemote = (p: { path: string }) => p.path.startsWith("remote:");

/**
 * Who can see the repository: the manifest and GitHub's answer combined, failing closed (the Rust twin is
 * `visibility::combined`). Public only when nothing says otherwise. A repository read through gh arrives combined.
 */
export function visibilityOf(p: Project): Visibility {
  if (p.remoteOnly) return p.remoteVisibility ?? "unknown";
  const declared = p.manifest?.state === "valid" ? p.manifest.value.visibility : "unknown";
  const said = [declared, p.githubVisibility ?? "unknown"];
  if (said.includes("private")) return "private";
  if (said.includes("internal")) return "internal";
  if (p.manifest?.state === "invalid") return "unknown";
  // while GitHub was not heard yet, "public" is only what the repository says of itself
  return said.includes("public") && p.gh !== "unread" ? "public" : "unknown";
}
/** The words of a privacy badge; a public repository has none. */
export const privacyLabel = (v: Visibility): string | null => (v === "public" ? null : v === "unknown" ? "visibility unknown" : v);
/** Internal and unknown count as private, so nothing leaks while a screen is shared. */
export const isPrivate = (p: Project) => visibilityOf(p) !== "public";

const REMOTE = /github\.com[:/]([^/\s]+)\/[^/\s]+?(?:\.git)?\/?$/;
export const LOCAL_ORG = "Local";

/** The org of a project: the manifest's `org`, else the owner in its GitHub remote, else "Local". */
export function orgOf(p: Project): string {
  if (p.manifest?.state === "valid" && p.manifest.value.org) return p.manifest.value.org;
  const m = p.remote ? REMOTE.exec(p.remote.trim()) : null;
  return m ? m[1] : LOCAL_ORG;
}

/** Projects grouped by org, orgs by name with "Local" last. */
export function groupByOrg(projects: Project[]): [string, Project[]][] {
  const by = new Map<string, Project[]>();
  for (const p of projects) by.set(orgOf(p), [...(by.get(orgOf(p)) ?? []), p]);
  return [...by.entries()].sort(([a], [b]) => (a === LOCAL_ORG ? 1 : b === LOCAL_ORG ? -1 : a.localeCompare(b)));
}

export interface OrgRow {
  project: string; path: string; private: boolean; visibility: Visibility; text: string; file: string; line: number;
  /** The scan's item id, for opening the detail panel. Tracked rows have ids too, but are not on the board. */
  id?: string; rowId?: string | null; priority?: string;
  /** Rows in any repository of the org that cite this row's id. */
  blocks: { project: string; text: string }[];
  why?: string;
  /** When the row's line was last committed, in seconds. */
  changed?: number;
}

/** A row's age, from when its line was last committed. */
export function changedText(changed: number, nowMs: number): string {
  const days = Math.floor(Math.max(0, nowMs / 1000 - changed) / 86_400);
  return days === 0 ? "changed less than a day ago" : `changed ${days} ${days === 1 ? "day" : "days"} ago`;
}

const PRIORITY = /\bP([0-3])\b/;
// what an acceptance check says is not what the row says
export const priorityOf = (text: string): string | undefined => PRIORITY.exec(withoutCheck(text))?.[0];

const row = (p: Project, it: Item, extra: Partial<OrgRow> = {}): OrgRow => ({
  project: p.name, path: p.path, private: isPrivate(p), visibility: visibilityOf(p), text: it.text, file: it.file, line: it.line,
  id: it.id, rowId: it.rowId, priority: priorityOf(it.text), blocks: [], changed: p.changed?.[`${it.file}:${it.line}`], ...extra,
});

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Items in the org that cite a row id, other than the row itself. */
function citing(all: Project[], rowId: string, self: Item): { project: string; text: string }[] {
  const re = new RegExp(`(?<![A-Za-z0-9-])${escapeRe(rowId)}(?![A-Za-z0-9-])`);
  const out: { project: string; text: string }[] = [];
  for (const p of all) {
    for (const it of [...p.items, ...(p.tracked ?? []).map((t) => t.item)]) {
      if (it !== self && it.state !== "done" && re.test(withoutCheck(it.text))) out.push({ project: p.name, text: it.text });
    }
  }
  return out;
}

const PRIO_ORDER = (r: OrgRow) => (r.priority ? Number(r.priority[1]) : 9);

/** Band 1: open owner and decision rows, and queue items held because a person must act. */
export function needsYou(all: Project[]): OrgRow[] {
  const rows: OrgRow[] = [];
  for (const p of all) {
    for (const t of p.tracked ?? []) {
      if ((t.kind !== "owner" && t.kind !== "decisions") || t.item.state === "done") continue;
      rows.push(row(p, t.item, { blocks: t.item.rowId ? citing(all, t.item.rowId, t.item) : [] }));
    }
    for (const h of p.queue.onHold) {
      if (/^(claimed by|stale claim|depends on)/.test(h.reason)) continue;
      const it = p.items.find((i) => i.id === h.id);
      if (it) rows.push(row(p, it, { why: h.reason, blocks: it.rowId ? citing(all, it.rowId, it) : [] }));
    }
  }
  return rows.sort((a, b) => PRIO_ORDER(a) - PRIO_ORDER(b) || b.blocks.length - a.blocks.length);
}

const BLOCKER = /\b(?:blocked (?:by|on)|waiting (?:on|for)|depends on)\s+([^.;,()]+)/i;

/** What an item says it is blocked by, or null when it gives no reason. */
export function blockerOf(text: string): string | null {
  const m = BLOCKER.exec(withoutCheck(text));
  return m ? m[1].trim().replace(/\s+/g, " ").slice(0, 80) : null;
}

export interface BlockedGroup { by: string; rows: OrgRow[] }

/** Band 2: blocked items across the org, grouped by what blocks them, largest group first. */
export function blocked(all: Project[]): BlockedGroup[] {
  const groups = new Map<string, OrgRow[]>();
  for (const p of all) {
    for (const it of p.items) {
      if (it.state !== "blocked") continue;
      const by = blockerOf(it.text) ?? "No reason given";
      groups.set(by, [...(groups.get(by) ?? []), row(p, it)]);
    }
  }
  return [...groups.entries()].map(([by, rows]) => ({ by, rows })).sort((a, b) => b.rows.length - a.rows.length || a.by.localeCompare(b.by));
}

/** The shared surface a claim row names: its second cell (rows are joined with " — "). */
export const surfaceOf = (text: string): string | undefined => {
  const parts = text.split(" — ");
  return parts.length > 1 ? parts[1].trim().toLowerCase() : undefined;
};

export interface Clash { surface: string; projects: string[]; private: boolean }

/** Areas that `in-flight` rows of more than one repository claim at the same time. */
export function clashes(all: Project[]): Clash[] {
  const by = new Map<string, Project[]>();
  for (const p of all) for (const t of p.tracked ?? []) {
    const s = t.kind === "in-flight" ? surfaceOf(t.item.text) : undefined;
    if (s && !by.get(s)?.includes(p)) by.set(s, [...(by.get(s) ?? []), p]);
  }
  return [...by].filter(([, ps]) => ps.length > 1).map(([surface, ps]) => ({ surface, projects: ps.map((p) => p.name), private: ps.some(isPrivate) }));
}

/** Open pull requests, or null when they were not asked for or could not be read, so an unknown is never shown as none. */
export const pullsOf = (p: Project): number | null => (p.gh === "ok" || p.gh === "no-remote" || p.prs.length > 0 ? p.prs.length : null);

/** Why some pull request counts are missing, in words; empty when all are known. */
export function pullsNote(all: Project[], useGh: boolean): string {
  // a folder without git has no pull requests to ask for
  const unknown = all.filter((p) => pullsOf(p) === null && (p.git || isRemote(p)));
  if (!unknown.length) return "";
  if (!useGh) return "Pull requests are not counted: turn on GitHub PRs above and scan again.";
  const away = unknown.filter(isRemote).length;
  const unasked = unknown.filter((p) => !isRemote(p) && p.gh === "off").length;
  const coming = unknown.filter((p) => !isRemote(p) && p.gh === "unread").length;
  const failed = unknown.length - away - unasked - coming;
  return [
    failed && `Pull requests could not be read for ${failed} of ${all.length}.`,
    coming && `Pull requests are still being read for ${coming} of ${all.length}.`,
    unasked && `Pull requests were not asked for in ${unasked} of ${all.length}: scan again.`,
    away && `Pull requests are not read for the ${away} not checked out.`,
    "The total leaves these out.",
  ].filter(Boolean).join(" ");
}

export interface Tally extends Counts { prs: number; /** Repositories whose pull requests are not known. */ prsUnknown: number; /** Null when nothing is tracked. */ percent: number | null }

/** The all-up numbers of a set of repositories. Something in progress counts as half done, as in each project's ring. */
export function tally(all: Project[]): Tally {
  const t: Tally = { partial: 0, todo: 0, blocked: 0, done: 0, prs: 0, prsUnknown: 0, percent: null };
  for (const p of all) {
    t.partial += p.counts.partial; t.todo += p.counts.todo; t.blocked += p.counts.blocked; t.done += p.counts.done;
    const n = pullsOf(p);
    if (n === null) t.prsUnknown++; else t.prs += n;
  }
  const total = t.partial + t.todo + t.blocked + t.done;
  if (total) t.percent = Math.round(((t.done + t.partial * 0.5) / total) * 100);
  return t;
}

export const HIDDEN_TEXT = "Private item";
/** Item text for display: masked for a private repository while Hide private is on. Ids and priority stay visible. */
export function shown(r: { text: string; private: boolean; rowId?: string | null }, hidePrivate: boolean): string {
  if (!(hidePrivate && r.private)) return r.text;
  return r.rowId ? `${r.rowId} — ${HIDDEN_TEXT}` : HIDDEN_TEXT;
}

const TYPE_WORD = { "depends-on": "depends on", informs: "informs", shares: "shares with" } as const;
/** A link as a sentence, never colour alone: "inferred" is spelled out. */
export function linkText(l: RepoLink): string {
  const verb = l.type ? TYPE_WORD[l.type] : "refers to";
  return `${l.from} ${verb} ${l.to}${l.what ? ` (${l.what})` : ""}${l.inferred ? " — inferred" : ""}`;
}
