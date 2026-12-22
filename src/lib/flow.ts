import type { Branch, Item, Pr, Project, Sel, State } from "./types";
import type { Palette } from "./mermaid";
import { STATE_META } from "./format";
import { itemView, PRIVATE_BRANCH } from "./board";
import { HIDDEN_TEXT } from "./org";

/** Text safe inside a quoted Mermaid label, hard-wrapped on word boundaries. */
export function label(s: string, max = 34, lines = 3): string {
  const clean = s.replace(/["<>`\[\]{}|]/g, "'").replace(/#/g, "#35;").replace(/\s+/g, " ").trim();
  const words = clean.split(" ");
  const out: string[] = [];
  let cur = "";
  for (const w of words) {
    if ((cur + " " + w).trim().length > max && cur) { out.push(cur); cur = w; } else cur = (cur + " " + w).trim();
  }
  if (cur) out.push(cur);
  if (out.length > lines) {
    const kept = out.slice(0, lines);
    kept[lines - 1] = Array.from(kept[lines - 1]).slice(0, max - 1).join("") + "…";
    return kept.join("<br/>");
  }
  return out.map((l) => (Array.from(l).length > max ? Array.from(l).slice(0, max - 1).join("") + "…" : l)).join("<br/>");
}

export const laneNodeId = (s: State | "git") => `lane_${s}`;
export const itemNodeId = (it: Item) => `item_${it.id}`;
export const prNodeId = (n: number) => `pr_${n}`;
export const branchNodeId = (i: number) => `br_${i}`;

/** Map a rendered node id back to what it stands for. */
export function selFromNode(nodeId: string, p: Project): Sel | null {
  if (nodeId.startsWith("lane_")) return { t: "lane", s: nodeId.slice(5) as State | "git" };
  if (nodeId.startsWith("item_")) return { t: "item", id: nodeId.slice(5) };
  if (nodeId.startsWith("pr_")) return { t: "pr", n: Number(nodeId.slice(3)) };
  if (nodeId.startsWith("br_")) {
    const b = p.branches[Number(nodeId.slice(3))];
    return b ? { t: "branch", name: b.name } : null;
  }
  return null;
}

export function selNodeId(sel: Sel | null, p: Project): string | null {
  if (!sel) return null;
  if (sel.t === "lane") return laneNodeId(sel.s);
  if (sel.t === "pr") return prNodeId(sel.n);
  if (sel.t === "branch") { const i = p.branches.findIndex((b) => b.name === sel.name); return i >= 0 ? branchNodeId(i) : null; }
  if (sel.t === "worktree") return null;
  const it = p.items.find((i) => i.id === sel.id);
  return it ? itemNodeId(it) : null;
}

const PER_LANE: Record<State, number> = { partial: 6, todo: 5, blocked: 5, done: 3 };

/** Project → lanes → items, with items that cite open PRs linked to them, and a git branch → PR chain. */
export function flowCode(p: Project, pal: Palette, sel: Sel | null, masked = false): string {
  const L: string[] = ["flowchart LR"];
  const cls = (n: string, fill: string, stroke: string) => L.push(`  classDef ${n} fill:${fill},stroke:${stroke},color:${pal.fg},stroke-width:1.5px`);
  cls("proj", pal.accentBg, pal.accent);
  cls("now", pal.accentBg, pal.accent);
  cls("next", pal.neutralBg, pal.muted);
  cls("blocked", pal.dangerBg, pal.danger);
  cls("done", pal.successBg, pal.success);
  cls("pr", pal.attentionBg, pal.attention);
  cls("branch", pal.surface, pal.border);
  cls("stale", pal.surface, pal.muted);
  L.push(`  classDef sel stroke-width:4px,stroke:${pal.fg}`);

  L.push(`  proj(["<b>${label(p.name, 24, 2)}</b><br/>${p.percent}% done"]):::proj`);
  const selId = selNodeId(sel, p);
  const shownPrs = new Set<number>();
  const edges: string[] = [];
  const mark = (id: string) => (id === selId ? ",sel" : "");

  (["partial", "todo", "blocked", "done"] as State[]).forEach((s) => {
    const all = p.items.filter((i) => i.state === s);
    if (all.length === 0) return;
    const m = STATE_META[s];
    const lid = laneNodeId(s);
    L.push(`  ${lid}{{"${m.glyph} ${m.label}<br/>${all.length}"}}:::${m.lane}${mark(lid)}`);
    edges.push(`  proj ==> ${lid}`);
    const shown = s === "done" ? all.slice(-PER_LANE[s]) : all.slice(0, PER_LANE[s]);
    for (const it of shown) {
      const id = itemNodeId(it);
      L.push(`  ${id}["${label(itemView(it, masked).full)}"]:::${m.lane}${mark(id)}`);
      edges.push(`  ${lid} --> ${id}`);
      for (const r of it.refs) if (p.prs.some((x) => x.number === r)) { shownPrs.add(r); edges.push(`  ${id} -.-> ${prNodeId(r)}`); }
    }
    if (all.length > shown.length) {
      const mid = `${lid}_more`;
      L.push(`  ${mid}["+${all.length - shown.length} more"]:::${m.lane}`);
      edges.push(`  ${lid} -.-> ${mid}`);
    }
  });

  const live = p.branches.map((b, i) => ({ b, i })).filter((x) => !x.b.isDefault && x.b.status !== "merged").slice(0, 6);
  if (live.length || p.prs.length) {
    const gid = laneNodeId("git");
    L.push(`  ${gid}{{"⑂ Branches<br/>${live.length} live · ${p.prs.length} PRs"}}:::branch${mark(gid)}`);
    edges.push(`  proj ==> ${gid}`);
    for (const { b, i } of live) {
      const id = branchNodeId(i);
      L.push(`  ${id}("${label(masked ? PRIVATE_BRANCH : b.name, 28, 2)}<br/>↑${b.ahead} · ${b.status}"):::${b.status === "stale" ? "stale" : "branch"}${mark(id)}`);
      edges.push(`  ${gid} --> ${id}`);
      if (b.pr !== null) { shownPrs.add(b.pr); edges.push(`  ${id} --> ${prNodeId(b.pr)}`); }
    }
    for (const x of p.prs.slice(0, 6)) {
      if (!shownPrs.has(x.number)) { shownPrs.add(x.number); edges.push(`  ${gid} --> ${prNodeId(x.number)}`); }
    }
  }
  for (const n of shownPrs) {
    const x = p.prs.find((y) => y.number === n) as Pr | undefined;
    if (x) L.push(`  ${prNodeId(n)}[["#35;${n} ${label(masked ? HIDDEN_TEXT : x.title, 26, 2)}${x.isDraft ? "<br/>draft" : ""}"]]:::pr${mark(prNodeId(n))}`);
  }
  return [...L, ...edges].join("\n");
}

export type { Branch };
