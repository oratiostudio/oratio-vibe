import { titleOf } from "./format";
import type { LinkReport, Project, RepoLink } from "./types";
import { label, type Palette } from "./mermaid";
import { blocked, isPrivate, linkText, needsYou, privacyLabel, visibilityOf } from "./org";

/** Past this many boxes, repositories with no links collapse into one "N unlinked" box (spec 7). */
export const MAX_BOXES = 12;
export const UNLINKED_ID = "unlinked";

export interface MapNode { id: string; repo: string; path: string | null; project?: Project }
export interface MapEdge { n: number; link: RepoLink }
/** A link's identity across rescans: its number only means something within one map. */
export const linkKey = (l: RepoLink) => `${l.from}\u0000${l.to}\u0000${l.inferred ? "i" : "d"}`;
export interface OrgMap { code: string; nodes: Record<string, MapNode>; edges: MapEdge[]; unlinked: number }

const ROLE_WORD: Record<string, string> = { code: "code", decisions: "decisions", docs: "docs", infra: "infra", other: "other" };
const roleOf = (p: Project) => (p.manifest?.state === "valid" && p.manifest.value.role ? ROLE_WORD[p.manifest.value.role] ?? "other" : null);

/** The text on an arrow: its number (so the list and the diagram agree), then what it carries. */
export const edgeText = (e: MapEdge) => `${e.n}. ${e.link.what || (e.link.type ? e.link.type.replace("-", " ") : "refers to")}`;
/** The number at the start of an edge label read back from the rendered diagram. */
export const edgeNumber = (text: string): number | null => { const m = /^\s*(\d+)\./.exec(text); return m ? Number(m[1]) : null; };

export interface MapOptions {
  /** Path of the repository whose tracker files are drawn beside its box ("show documents"). */
  expanded?: string | null;
  maxBoxes?: number;
}

/**
 * Mermaid flowchart, one box per repository. Declared links are solid, inferred ones dashed and labelled "inferred".
 * Every id in the code is made here (`r0`, `d0_1`), never taken from text; every label goes through `label()`.
 */
export function orgMap(orgProjects: Project[], all: Project[], report: LinkReport, pal: Palette, opts: MapOptions = {}): OrgMap {
  // links that start or end in the org, declared ones first
  const inOrg = new Set(orgProjects.map((p) => p.path));
  const links = report.links.filter((l) => (l.fromPath && inOrg.has(l.fromPath)) || (l.toPath && inOrg.has(l.toPath))).sort((a, b) => Number(a.inferred) - Number(b.inferred));
  const edges: MapEdge[] = links.map((link, i) => ({ n: i + 1, link }));
  const byPath = new Map(all.map((p) => [p.path, p]));

  // boxes: every project of the org, plus link targets (scanned elsewhere, or placeholders)
  const key = (path: string | null, name: string) => (path ? path : `ext:${name.toLowerCase()}`);
  const boxes = new Map<string, { repo: string; path: string | null; project?: Project }>();
  for (const p of orgProjects) boxes.set(p.path, { repo: p.name, path: p.path, project: p });
  const endpoint = (path: string | null, name: string) => {
    const k = key(path, name);
    if (!boxes.has(k)) boxes.set(k, { repo: name, path, project: path ? byPath.get(path) : undefined });
    return k;
  };
  const ends = edges.map((e) => ({ e, a: endpoint(e.link.fromPath, e.link.from), b: endpoint(e.link.toPath, e.link.to) }));
  const linked = new Set(ends.flatMap((x) => [x.a, x.b]));
  // the repository whose documents are shown is always drawn, even when it has no links
  if (opts.expanded && boxes.has(opts.expanded)) linked.add(opts.expanded);

  const max = opts.maxBoxes ?? MAX_BOXES;
  const collapse = boxes.size > max;
  const order = [...boxes.keys()].filter((k) => !collapse || linked.has(k)).sort((a, b) => boxes.get(a)!.repo.localeCompare(boxes.get(b)!.repo));
  const unlinked = collapse ? boxes.size - order.length : 0;
  const idOf = new Map(order.map((k, i) => [k, `r${i}`]));

  const needs = needsYou(orgProjects);
  const held = blocked(orgProjects).flatMap((g) => g.rows);
  const nodes: Record<string, MapNode> = {};
  const L: string[] = ["flowchart LR"];
  const cls = (n: string, fill: string, stroke: string) => L.push(`  classDef ${n} fill:${fill},stroke:${stroke},color:${pal.fg},stroke-width:1.5px`);
  cls("pub", pal.accentBg, pal.accent);
  cls("priv", pal.neutralBg, pal.muted);
  cls("ph", pal.surface, pal.border);

  for (const k of order) {
    const b = boxes.get(k)!;
    const id = idOf.get(k)!;
    nodes[id] = { id, repo: b.repo, path: b.path, project: b.project };
    const p = b.project;
    const lines = [`<b>${label(b.repo, 28, 2)}</b>`];
    if (!p) {
      lines.push("not scanned");
      L.push(`  ${id}["${lines.join("<br/>")}"]:::ph`);
      continue;
    }
    const role = roleOf(p);
    lines.push(`${role ? `${role} · ` : ""}${p.noTracker ? "No task list" : `${p.percent}%`}`);
    const n = needs.filter((r) => r.path === p.path).length;
    const h = held.filter((r) => r.path === p.path).length;
    if (n || h) lines.push(`${n ? `✋ ${n} need you` : ""}${n && h ? " · " : ""}${h ? `⛔ ${h} blocked` : ""}`);
    const priv = isPrivate(p);
    if (priv) lines.push(`🔒 ${privacyLabel(visibilityOf(p))}`);
    L.push(`  ${id}["${lines.join("<br/>")}"]:::${priv ? "priv" : "pub"}`);
  }
  if (unlinked > 0) {
    nodes[UNLINKED_ID] = { id: UNLINKED_ID, repo: `${unlinked} not linked`, path: null };
    L.push(`  ${UNLINKED_ID}["${unlinked} repositories with no links"]:::ph`);
  }

  // "show documents": the tracker files of one repository, drawn beside its box
  const exp = opts.expanded ? order.find((k) => boxes.get(k)?.path === opts.expanded) : undefined;
  if (exp) {
    const p = boxes.get(exp)!.project;
    const files = [...new Set([...(p?.sources ?? []), ...(p?.manifest?.state === "valid" ? [".agentic/project.toml"] : [])])].slice(0, 12);
    files.forEach((f, j) => {
      const d = `d${j}`;
      nodes[d] = { id: d, repo: boxes.get(exp)!.repo, path: boxes.get(exp)!.path };
      L.push(`  ${d}(["${label(f, 30, 2)}"]):::ph`);
      L.push(`  ${idOf.get(exp)} --- ${d}`);
    });
  }

  for (const { e, a, b } of ends) {
    const from = idOf.get(a), to = idOf.get(b);
    if (!from || !to) continue;
    const text = `"${label(edgeText(e) + (e.link.inferred ? " (inferred)" : ""), 26, 2)}"`;
    L.push(e.link.inferred ? `  ${from} -.->|${text}| ${to}` : `  ${from} -->|${text}| ${to}`);
  }
  return { code: L.join("\n"), nodes, edges, unlinked };
}

/** What is behind a link, on both sides, for the drill-down panel. Row text is the caller's to mask. */
export interface Drill { sentence: string; from: { file: string; line: number; note: string; private: boolean }[]; to: { project: string | null; files: string[]; rows: { text: string; private: boolean; rowId: string | null; file: string; line: number }[] } }

export function drillDown(link: RepoLink, all: Project[]): Drill {
  const target = link.toPath ? all.find((p) => p.path === link.toPath) : undefined;
  const cited = new Set(link.evidence.map((e) => /^cites ([A-Z][A-Za-z0-9-]*)$/.exec(e.note)?.[1]).filter((x): x is string => !!x));
  const rows = target
    ? [...target.items, ...(target.tracked ?? []).map((t) => t.item)].filter((i) => i.rowId && cited.has(i.rowId))
        .map((i) => ({ text: titleOf(i), private: isPrivate(target), rowId: i.rowId ?? null, file: i.file, line: i.line }))
    : [];
  return {
    sentence: linkText(link),
    from: link.evidence.map((e) => { const src = all.find((p) => p.path === e.project); return { file: e.file, line: e.line, note: e.note, private: src ? isPrivate(src) : true }; }),
    to: { project: target?.name ?? null, files: target ? target.sources : [], rows },
  };
}
