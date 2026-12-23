// The Toolchain tab's picture: which nodes and lines a report gives, and where they sit. Every name that Hide private masks
// is replaced here, so nothing the component draws or says aloud can hold it.
import { PRIVATE_BRANCH } from "./board";
import { AGENT_NAMES } from "./agents";
import { HIDDEN_TEXT } from "./org";
import type { ToolchainReport, ToolchainTool } from "./types";

export const EXAMPLE = `# .agentic/project.toml
schema = 1          # leave out if the file already has it

[[tools]]
name = "blender"    # for an MCP server, its name in .mcp.json
kind = "app"        # "mcp" or "app"
makes = "3D models"
folder = "assets/models"
branches = ["art/*"] # branches that need it
`;

export type Column = 0 | 1 | 2 | 3;
export const COLUMNS = ["Who worked", "Tools", "What they make", "Where it lands"] as const;
export interface Node { id: string; col: Column; row: number; kicker: string; name: string; status: string; tone: "plain" | "warn"; details: [string, string][]; url?: string; file?: { dir: string; name: string } }
/** history: read from git. setup: set up in the project, not proof of use. missing: set up, and the tool was not found. */
export type EdgeKind = "history" | "setup" | "missing";
export interface Edge { from: string; to: string; kind: EdgeKind; who: string[]; on: string[] }
export interface Graph { nodes: Node[]; edges: Edge[]; banner: { text: string; node: string } | null }

export const EDGE_WORDS: Record<EdgeKind, string> = {
  history: "read from git history",
  setup: "set up in the project, not proof of use",
  missing: "needs a tool that is missing",
};

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const listed = (xs: string[]) => (xs.length ? [...new Set(xs)].join(", ") : "None seen");

export function toolStatus(t: Pick<ToolchainTool, "kind" | "status" | "detected">): string {
  if (t.status === "found") return t.kind === "app" ? "Installed" : "Program found";
  if (t.status === "missing") return t.kind === "app" ? "App not found" : "Program not found";
  return t.kind === "mcp" && !t.detected ? "Unknown: not in .mcp.json" : "Unknown from here";
}

const KIND_WORDS: Record<ToolchainTool["kind"], string> = { mcp: "MCP server", app: "App", language: "Language" };

/** The folder and the name apart, so a narrow node can cut the folder and keep the name. */
function fileParts(file: string): { dir: string; name: string } {
  const at = file.lastIndexOf("/") + 1;
  return { dir: file.slice(0, at), name: file.slice(at) };
}

/** "Cargo.toml in the top folder": the file that revealed a language tool, in words. */
function foundIn(file: string): string {
  const { dir, name } = fileParts(file);
  return dir ? `${name} in the ${dir.slice(0, -1)} folder` : `${name} in the top folder`;
}

function howTo(t: ToolchainTool, name: string): string {
  if (t.kind === "language") return `Install ${name} if you do not have it. If you do, it may be somewhere this view does not look.`;
  if (t.kind === "app") return `Install ${name} in your Applications folder, then open this view again.`;
  return t.detected
    ? `Install the program that .mcp.json starts for ${name}, then open this view again.`
    : `Add ${name} to .mcp.json, or set it up in your AI tool's own settings (which this view does not read).`;
}

export function buildGraph(r: ToolchainReport, masked: boolean): Graph {
  const toolName = r.tools.map((t, i) => (masked ? `Tool ${i + 1}` : t.name));
  const folderName = r.folders.map((f, i) => (masked ? `Folder ${i + 1}` : f.path));
  const folderMakes = (m: string | null) => (masked || !m ? "Assets" : m);
  const branchName = r.targets.map((t) => (masked ? PRIVATE_BRANCH : t.branch));
  const targetName = r.targets.map((t, i) =>
    t.pr === null ? branchName[i] : masked ? `PR #${t.pr} — ${HIDDEN_TEXT}` : t.title || `PR #${t.pr}`);
  const whoName = r.who.map((w) => (w.agent ? AGENT_NAMES[w.agent] : `Author ${w.author}`));

  const edges = new Map<string, Edge>();
  const link = (from: string, to: string, kind: EdgeKind, who?: string, on?: string) => {
    const key = `${from} ${to}`;
    const e = edges.get(key) ?? { from, to, kind, who: [], on: [] };
    if (who && !e.who.includes(who)) e.who.push(who);
    if (on && !e.on.includes(on)) e.on.push(on);
    edges.set(key, e);
  };

  r.tools.forEach((t, i) => {
    // .mcp.json is Claude Code's project file, so only Claude is shown as set up with what it lists
    if (t.detected) r.who.forEach((w, n) => { if (w.agent === "claude") link(`w${n}`, `t${i}`, "setup", `w${n}`); });
    if (t.folder !== null) link(`t${i}`, `f${t.folder}`, t.status === "missing" ? "missing" : "setup");
  });
  r.targets.forEach((t, i) => {
    const g = `g${i}`;
    for (const w of t.work) {
      const id = `w${w.who}`;
      for (const f of w.folders) link(id, `f${f}`, "history", id, g);
      if (w.other || w.folders.length === 0) link(id, g, "history", id, g);
    }
    for (const f of t.folders) {
      link(`f${f}`, g, "history", undefined, g);
      for (const w of t.work) if (w.folders.includes(f)) link(`f${f}`, g, "history", `w${w.who}`, g);
    }
    for (const n of t.needs) {
      const f = r.tools[n].folder;
      // already joined through the folder
      if (f === null || !t.folders.includes(f)) link(`t${n}`, g, r.tools[n].status === "missing" ? "missing" : "setup", undefined, g);
    }
  });

  const nodes: Node[] = [];
  const count = [0, 0, 0, 0];
  const add = (col: Column, n: Omit<Node, "col" | "row">) => nodes.push({ ...n, col, row: count[col]++ });

  r.who.forEach((w, n) => {
    const work = r.targets.flatMap((t, i) => t.work.filter((x) => x.who === n).map((x) => ({ x, i })));
    const involved = work.every((b) => b.x.involvedOnly);
    const tools = w.agent === "claude" ? toolName.filter((_, i) => r.tools[i].detected) : [];
    add(0, {
      id: `w${n}`, kicker: w.agent ? "Agent" : "No sign of an AI agent", name: whoName[n], tone: "plain",
      status: involved && work.length ? "Reviewed or helped" : w.commits ? plural(w.commits, "commit") : "Named by a branch or pull request",
      details: [
        ["Worked on", listed(work.map((b) => targetName[b.i]))],
        ["Changed asset folders", listed(work.flatMap((b) => b.x.folders.map((f) => folderName[f])))],
        ...(w.agent === "claude" ? [["Tools set up for it here", listed(tools)] as [string, string]] : []),
      ],
    });
  });

  // tools that fill a folder sit level with it, so their lines do not cross
  const order = r.tools.map((_, i) => i).sort((a, b) => (r.tools[a].folder ?? Infinity) - (r.tools[b].folder ?? Infinity) || a - b);
  for (const i of order) {
    const t = r.tools[i];
    const needed = r.targets.map((x, n) => (x.needs.includes(i) ? branchName[n] : null)).filter((x): x is string => x !== null);
    // the language and the file's folder say what the masked name stands for, so both go with it
    const file = masked ? null : t.file;
    add(1, {
      id: `t${i}`, kicker: t.language && !masked ? `${KIND_WORDS[t.kind]} · ${t.language}` : KIND_WORDS[t.kind], name: toolName[i],
      status: toolStatus(t), file: file ? fileParts(file) : undefined, tone: t.status === "missing" ? "warn" : "plain",
      details: [
        ["Status", toolStatus(t)],
        t.kind === "language"
          ? ["Found from", file ? foundIn(file) : "A file in the project"]
          : ["Listed in", [t.detected ? ".mcp.json" : "", t.declared ? ".agentic/project.toml" : ""].filter(Boolean).join(" and ")],
        ["Fills", t.folder === null ? "No folder listed" : folderName[t.folder]],
        ["Branches that need it", listed(needed)],
        ...(t.status === "found" ? [] : [["How to set it up", howTo(t, toolName[i])] as [string, string]]),
      ],
    });
  }

  r.folders.forEach((f, i) => {
    const files = f.files === null ? "Files not counted" : plural(f.files, "file");
    add(2, {
      id: `f${i}`, kicker: folderMakes(f.makes), name: folderName[i], status: files, tone: "plain",
      details: [
        ["Tracked by git", files],
        ["Filled by", listed(toolName.filter((_, n) => r.tools[n].folder === i))],
        ["Changed on", listed(targetName.filter((_, n) => r.targets[n].folders.includes(i)))],
      ],
    });
  });

  const first = (i: number) => Math.min(Infinity, ...r.targets[i].folders);
  const targets = r.targets.map((_, i) => i).sort((a, b) => first(a) - first(b) || a - b);
  for (const i of targets) {
    const t = r.targets[i];
    const missing = t.needs.filter((n) => r.tools[n].status === "missing").map((n) => toolName[n]);
    const state = t.state === "open" ? "Open pull request" : t.state === "merged" ? "Merged" : "No pull request";
    add(3, {
      id: `g${i}`, kicker: t.pr === null ? "Branch" : "Pull request", name: targetName[i],
      status: missing.length ? `Needs ${missing.join(", ")}` : state, tone: missing.length ? "warn" : "plain",
      details: [
        ["Branch", branchName[i]],
        ["State", t.pr === null ? state : `${state} (#${t.pr})`],
        ["Who", listed(t.work.map((w) => whoName[w.who]))],
        ["Asset folders changed", listed(t.folders.map((f) => folderName[f]))],
        ["Tools it needs", listed(t.needs.map((n) => toolName[n]))],
      ],
      url: t.url?.startsWith("https://github.com/") ? t.url : undefined,
    });
  }

  const missing = r.tools.flatMap((t, i) => (t.status === "missing" ? [i] : []));
  let banner: Graph["banner"] = null;
  if (missing.length) {
    const i = missing[0];
    const branch = r.targets.findIndex((t) => t.needs.includes(i));
    const what = `${toolName[i]}, which was not found on this computer`;
    banner = {
      text: `${missing.length === 1 ? "1 tool is missing." : `${missing.length} tools are missing.`} ${branch < 0 ? `This project lists ${what}.` : `${branchName[branch]} needs ${what}.`}`,
      node: `t${i}`,
    };
  }
  return { nodes, edges: [...edges.values()], banner };
}

/** The lines that stay strong while a node is selected. */
export function litEdge(e: Edge, selected: string): boolean {
  if (e.from === selected || e.to === selected) return true;
  return selected.startsWith("w") ? e.who.includes(selected) : selected.startsWith("g") && e.on.includes(selected);
}

export const NODE = { w: 208, h: 76, step: 100, top: 36, gap: 56 };
const GAP = (NODE.step - NODE.h) / 2;
export const nodeX = (col: number) => col * (NODE.w + NODE.gap);
export const nodeY = (row: number) => NODE.top + row * NODE.step;
export const size = (g: Graph) => ({ w: nodeX(3) + NODE.w, h: nodeY(Math.max(1, ...g.nodes.map((n) => n.row + 1))) });

/** A line to the next column is one curve. A longer one runs in the space between two rows, so it never crosses a box and
 * looks joined to it. */
export function edgePath(from: Pick<Node, "col" | "row">, to: Pick<Node, "col" | "row">): string {
  const x1 = nodeX(from.col) + NODE.w, y1 = nodeY(from.row) + NODE.h / 2;
  const x2 = nodeX(to.col), y2 = nodeY(to.row) + NODE.h / 2;
  const half = NODE.gap / 2;
  if (to.col - from.col === 1) return `M${x1} ${y1} C${x1 + half} ${y1} ${x1 + half} ${y2} ${x2} ${y2}`;
  const lane = from.row < to.row ? nodeY(to.row) - GAP : nodeY(to.row) + NODE.h + GAP;
  return `M${x1} ${y1} C${x1 + half} ${y1} ${x1 + half} ${lane} ${x1 + NODE.gap} ${lane} L${x2 - NODE.gap} ${lane} C${x2 - half} ${lane} ${x2 - half} ${y2} ${x2} ${y2}`;
}
