import type { EvidenceInfo, Item, LinkReport, Project, RepoLink, Visibility, WorktreeEvidenceRow } from "./types";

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
  return said.includes("public") ? "public" : "unknown";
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
}

const PRIORITY = /\bP([0-3])\b/;
export const priorityOf = (text: string): string | undefined => PRIORITY.exec(text)?.[0];

const row = (p: Project, it: Item, extra: Partial<OrgRow> = {}): OrgRow => ({
  project: p.name, path: p.path, private: isPrivate(p), visibility: visibilityOf(p), text: it.text, file: it.file, line: it.line,
  id: it.id, rowId: it.rowId, priority: priorityOf(it.text), blocks: [], ...extra,
});

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Items in the org that cite a row id, other than the row itself. */
function citing(all: Project[], rowId: string, self: Item): { project: string; text: string }[] {
  const re = new RegExp(`(?<![A-Za-z0-9-])${escapeRe(rowId)}(?![A-Za-z0-9-])`);
  const out: { project: string; text: string }[] = [];
  for (const p of all) {
    for (const it of [...p.items, ...(p.tracked ?? []).map((t) => t.item)]) {
      if (it !== self && it.state !== "done" && re.test(it.text)) out.push({ project: p.name, text: it.text });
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
  const m = BLOCKER.exec(text);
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

export interface FlightRow extends OrgRow {
  kind: "claim" | "partial" | "pr"; surface?: string; clash?: string[];
  /** Pull request rows: the head branch, to match a worktree. */
  branch?: string;
  /** worktree-core's verdict for the worktree on that branch, when there is one and it was read. Display only. */
  evidence?: EvidenceInfo;
}
const BOT = /dependabot|renovate/i;

/** The shared surface a claim row names: its second cell (rows are joined with " — "). */
export const surfaceOf = (text: string): string | undefined => {
  const parts = text.split(" — ");
  return parts.length > 1 ? parts[1].trim().toLowerCase() : undefined;
};

/** Band 3: claims, partly done items and open pull requests. Two claims naming one surface in different repositories are flagged. */
export function inFlight(all: Project[]): FlightRow[] {
  const rows: FlightRow[] = [];
  for (const p of all) {
    for (const t of p.tracked ?? []) if (t.kind === "in-flight") rows.push({ ...row(p, t.item), kind: "claim", surface: surfaceOf(t.item.text) });
    for (const it of p.items) if (it.state === "partial") rows.push({ ...row(p, it), kind: "partial" });
    for (const pr of p.prs) {
      if (BOT.test(pr.author) || BOT.test(pr.branch)) continue;
      rows.push({ project: p.name, path: p.path, private: isPrivate(p), visibility: visibilityOf(p), text: `PR #${pr.number} ${pr.title}`, file: pr.url, line: 0, blocks: [], kind: "pr", branch: pr.branch });
    }
  }
  for (const r of rows) {
    if (r.kind !== "claim" || !r.surface) continue;
    const others = rows.filter((o) => o !== r && o.kind === "claim" && o.surface === r.surface && o.project !== r.project).map((o) => o.project);
    if (others.length) r.clash = others;
  }
  return rows;
}

/** Attach evidence to pull request rows whose branch has a linked worktree (same project, same branch). Other rows are untouched. */
export function withEvidence(rows: FlightRow[], byProject: Record<string, WorktreeEvidenceRow[]>): FlightRow[] {
  return rows.map((r) => {
    const e = r.kind === "pr" && r.branch ? byProject[r.path]?.find((x) => x.branch === r.branch)?.evidence : undefined;
    return e ? { ...r, evidence: e } : r;
  });
}

/** Band 4: the first ready queue items of each repository. */
export function nextUp(all: Project[], perRepo = 3): OrgRow[] {
  const rows: OrgRow[] = [];
  for (const p of all) {
    for (const e of p.queue.ready.slice(0, perRepo)) {
      const it = p.items.find((i) => i.id === e.id);
      if (it) rows.push(row(p, it));
    }
  }
  return rows;
}

export const HIDDEN_TEXT = "Private item";
/** Item text for display: masked for a private repository while Hide private is on. Ids and priority stay visible. */
export function shown(r: { text: string; private: boolean; rowId?: string | null }, hidePrivate: boolean): string {
  if (!(hidePrivate && r.private)) return r.text;
  return r.rowId ? `${r.rowId} — ${HIDDEN_TEXT}` : HIDDEN_TEXT;
}

/** Links that start in one of these projects, declared ones first. */
export function linksFor(report: LinkReport, projects: Project[]): RepoLink[] {
  const paths = new Set(projects.map((p) => p.path));
  return report.links.filter((l) => l.fromPath && paths.has(l.fromPath)).sort((a, b) => Number(a.inferred) - Number(b.inferred));
}

const TYPE_WORD = { "depends-on": "depends on", informs: "informs", shares: "shares with" } as const;
/** A link as a sentence, never colour alone: "inferred" is spelled out. */
export function linkText(l: RepoLink): string {
  const verb = l.type ? TYPE_WORD[l.type] : "refers to";
  return `${l.from} ${verb} ${l.to}${l.what ? ` (${l.what})` : ""}${l.inferred ? " — inferred" : ""}`;
}
