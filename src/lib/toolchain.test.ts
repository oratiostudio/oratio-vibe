import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ToolchainGraph } from "../components/ToolchainView";
import { buildGraph, edgePath, litEdge, nodeY } from "./toolchain";
import type { ToolchainReport } from "./types";

// Every name a private repository could give away says "llama".
const report = (o: Partial<ToolchainReport> = {}): ToolchainReport => ({
  github: "ok", more: 0, warnings: [],
  who: [{ agent: "claude", author: null, commits: 2 }, { agent: null, author: 1, commits: 1 }],
  tools: [
    { name: "llama-paint", kind: "mcp", status: "missing", detected: true, declared: true, makes: "Llama textures", folder: 0, branches: ["llama-*"] },
    { name: "Llama Draw", kind: "app", status: "unknown", detected: false, declared: true, makes: null, folder: null, branches: [] },
  ],
  folders: [{ path: "assets/llama", makes: "Llama textures", files: 3 }],
  targets: [
    { branch: "llama-coat", pr: null, title: null, url: null, state: "branch", folders: [], needs: [0], work: [{ who: 0, commits: 2, involvedOnly: false, folders: [], other: true }] },
    { branch: "claude/llama", pr: 7, title: "Llama hats", url: "https://github.com/example/llama/pull/7", state: "open", folders: [0], needs: [], work: [{ who: 1, commits: 1, involvedOnly: false, folders: [0], other: false }] },
  ],
  ...o,
});
const lines = (r: ToolchainReport) => buildGraph(r, false).edges.map((e) => `${e.from}>${e.to} ${e.kind}`).sort();
const render = (r: ToolchainReport, masked = false, initial: string | null = null) => renderToStaticMarkup(createElement(ToolchainGraph, { report: r, masked, initial }));

describe("toolchain picture", () => {
  it("draws only the links the data supports", () => {
    expect(lines(report())).toEqual([
      "f0>g1 history",
      "t0>f0 missing",
      "t0>g0 missing",
      "w0>g0 history",
      "w0>t0 setup",
      "w1>f0 history",
    ]);
    // no .mcp.json entry, no agent-to-tool line
    const none = report();
    none.tools[0].detected = false;
    expect(lines(none)).not.toContain("w0>t0 setup");
  });

  it("warns about a missing tool and never about an unknown one", () => {
    const g = buildGraph(report(), false);
    expect(g.banner).toEqual({ text: "1 tool is missing. llama-coat needs llama-paint, which was not found on this computer.", node: "t0" });
    expect(g.nodes.filter((n) => n.tone === "warn").map((n) => n.id)).toEqual(["t0", "g0"]);
    const found = report();
    found.tools[0].status = "unknown";
    expect(buildGraph(found, false).banner).toBeNull();
  });

  it("keeps who worked together with where it went", () => {
    const g = buildGraph(report(), false);
    const lit = (id: string) => g.edges.filter((e) => litEdge(e, id)).map((e) => `${e.from}>${e.to}`).sort();
    expect(lit("w1")).toEqual(["f0>g1", "w1>f0"]);
    expect(lit("g1")).toEqual(["f0>g1", "w1>f0"]);
  });

  it("does not claim a pull request for an agent only a branch name points to", () => {
    const r = report();
    r.who[0].commits = 0;
    expect(buildGraph(r, false).nodes[0].status).toBe("Named by a branch or pull request");
  });

  it("runs long lines between rows", () => {
    const d = edgePath({ col: 0, row: 0 }, { col: 3, row: 2 });
    expect(d).toContain(`L736 ${nodeY(2) - 12}`);
  });

  it("masks branches, titles, folders and tools everywhere, and keeps agents and states", () => {
    for (const selected of [null, "w0", "t0", "t1", "f0", "g0", "g1"]) {
      expect(render(report(), false, selected)).toMatch(/llama/i);
      expect(render(report(), true, selected)).not.toMatch(/llama/i);
    }
    const html = render(report(), true);
    for (const t of ["Claude", "Author 1", "Tool 1", "Folder 1", "Private branch", "PR #7 — Private item", "3 files"]) expect(html).toContain(t);
  });

  it("gives every node an accessible name and a text list of the links", () => {
    const html = render(report());
    expect(html).toContain('aria-label="MCP server llama-paint, Program not found"');
    expect(html).toContain("Toolchain as a list");
    expect(html).toContain("Agent Claude to MCP server llama-paint: set up in the project, not proof of use");
  });

  it("explains what to add when there is nothing", () => {
    const html = render(report({ who: [], tools: [], folders: [], targets: [] }));
    expect(html).toContain("Nothing to show yet");
    expect(html).toContain("[[tools]]");
  });
});
