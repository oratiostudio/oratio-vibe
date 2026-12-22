import { describe, expect, it } from "vitest";
import type { Palette } from "./mermaid";
import type { LinkReport, Project, RepoLink } from "./types";
import { drillDown, edgeNumber, edgeText, linkKey, MAX_BOXES, orgMap, UNLINKED_ID } from "./orgmap";

const pal = new Proxy({}, { get: () => "#123456" }) as unknown as Palette;

function proj(name: string, vis: "public" | "private" | "unknown" = "public", extra: Partial<Project> = {}): Project {
  return {
    path: `/r/${name}`, name, git: true, githubDir: false, agentic: true, signals: [], branch: "main", defaultBranch: "main", dirty: 0, remote: null,
    lastCommitTs: 0, worktrees: 1, items: [], counts: { done: 1, partial: 0, todo: 1, blocked: 0 }, percent: 50, codeTodos: [], codeTodoTotal: 0,
    sources: ["ROADMAP.md"], branches: [], prs: [], gh: "off", queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
    manifest: { state: "valid", value: { schema: 1, org: "acme", role: "code", visibility: vis, trackers: [], links: [] } }, tracked: [], noTracker: false, ...extra,
  };
}
const link = (o: Partial<RepoLink> = {}): RepoLink => ({ from: "acme/a", to: "acme/b", fromPath: "/r/a", toPath: "/r/b", type: "informs", what: "decisions", inferred: false, evidence: [], ...o });
const report = (links: RepoLink[]): LinkReport => ({ links, warnings: [] });

describe("org map", () => {
  it("draws one box per repository, solid for declared and dashed for inferred links", () => {
    const a = proj("a", "private"), b = proj("b");
    const m = orgMap([a, b], [a, b], report([link(), link({ from: "acme/b", to: "acme/a", fromPath: "/r/b", toPath: "/r/a", type: null, what: "", inferred: true })]), pal);
    expect(m.code.startsWith("flowchart LR")).toBe(true);
    expect(m.code).toContain("r0[");
    expect(m.code).toMatch(/r0 -->\|"1\. decisions"\| r1/);
    expect(m.code).toMatch(/r1 -\.->\|"2\. refers to \(inferred\)"\| r0/);
    expect(m.code).toContain("🔒 private");
    expect(m.code).toContain("code · 50%");
    expect(m.nodes.r0.path).toBe("/r/a");
  });

  it("shows No tracker, counts, and a placeholder for a repository that was not scanned", () => {
    const a = proj("a", "public", { noTracker: true });
    const m = orgMap([a], [a], report([link({ to: "acme/web", toPath: null })]), pal);
    expect(m.code).toContain("No task list");
    expect(m.code).toContain("not scanned");
    expect(m.code).toContain(":::ph");
    expect(Object.values(m.nodes).some((n) => n.path === null && n.repo === "acme/web")).toBe(true);
  });

  it("collapses repositories with no links into one box past the limit", () => {
    const ps = Array.from({ length: MAX_BOXES + 3 }, (_, i) => proj(`p${String(i).padStart(2, "0")}`));
    const m = orgMap(ps, ps, report([link({ from: "acme/p00", to: "acme/p01", fromPath: "/r/p00", toPath: "/r/p01" })]), pal);
    expect(m.unlinked).toBe(MAX_BOXES + 1);
    expect(m.code).toContain(`${UNLINKED_ID}["${MAX_BOXES + 1} repositories with no links"]`);
    expect(m.code).not.toContain("p05");
    // at or under the limit nothing collapses
    const few = ps.slice(0, 3);
    expect(orgMap(few, few, report([]), pal).unlinked).toBe(0);
  });

  it("draws a repository's tracker files beside its box when asked", () => {
    const a = proj("a", "public", { sources: ["ROADMAP.md", "OWNER_ACTIONS.md"] }), b = proj("b");
    const m = orgMap([a, b], [a, b], report([link()]), pal, { expanded: "/r/a" });
    expect(m.code).toContain("OWNER_ACTIONS.md");
    expect(m.code).toMatch(/r0 --- d\d/);
    expect(orgMap([a, b], [a, b], report([link()]), pal).code).not.toContain("OWNER_ACTIONS.md");
  });

  it("cannot be injected through a repository name, a link label or a file name", () => {
    const evil = 'x"]\n  click r0 call alert(1)\n  r9["<img src=x onerror=alert(1)>';
    const a = proj(evil, "public", { sources: [evil] }), b = proj("b");
    const l = link({ from: evil, to: evil, what: evil, fromPath: a.path });
    const m = orgMap([a, b], [a, b], report([l]), pal, { expanded: a.path });
    for (const line of m.code.split("\n")) {
      expect(line).not.toMatch(/^\s*click\b/);
      expect(line).not.toContain("<img");
      expect(line).not.toContain("onerror=alert(1)>");
    }
    // every line is one of: header, classDef, node, edge
    for (const line of m.code.split("\n")) expect(line).toMatch(/^(flowchart LR|  classDef |  r\d+\[|  r\d+ (-->|-\.->|---)|  d\d+\(\[|  unlinked\[)/);
    expect((m.code.match(/\n  r\d+\[/g) ?? []).length).toBe(2);
  });

  it("reads an edge number back from its label", () => {
    expect(edgeNumber("3. decisions (inferred)")).toBe(3);
    expect(edgeNumber("decisions")).toBeNull();
    expect(edgeText({ n: 2, link: link({ what: "", type: "depends-on" }) })).toBe("2. depends on");
  });

  it("drills down to what is behind a link on both sides", () => {
    const owner = proj("b", "private", { tracked: [{ kind: "owner", item: { id: "t0", text: "Q54 Decide pricing", state: "todo", kind: "checkbox", file: "OWNER_ACTIONS.md", line: 4, section: "", refs: [], tag: null, hash: "", rowId: "Q54" } }] });
    const l = link({ type: null, what: "cites its owner and decision rows", inferred: true, evidence: [{ project: "/r/a", file: "ROADMAP.md", line: 3, note: "cites Q54" }] });
    const d = drillDown(l, [proj("a"), owner]);
    expect(d.from).toEqual([{ file: "ROADMAP.md", line: 3, note: "cites Q54", private: true }].map((x) => ({ ...x, private: false })));
    expect(d.to.rows).toHaveLength(1);
    expect(d.to.rows[0]).toMatchObject({ rowId: "Q54", private: true, file: "OWNER_ACTIONS.md", line: 4 });
    expect(d.to.files).toEqual(["ROADMAP.md"]);
    expect(drillDown(link({ toPath: null }), []).to).toEqual({ project: null, files: [], rows: [] });
  });

  it("keeps the repository whose documents are shown, even when it has no links and the rest collapse", () => {
    const ps = Array.from({ length: MAX_BOXES + 3 }, (_, i) => proj(`p${String(i).padStart(2, "0")}`));
    const l = link({ from: "acme/p00", to: "acme/p01", fromPath: "/r/p00", toPath: "/r/p01" });
    const m = orgMap(ps, ps, report([l]), pal, { expanded: "/r/p07" });
    expect(m.unlinked).toBe(MAX_BOXES);
    expect(Object.values(m.nodes).some((n) => n.repo === "p07")).toBe(true);
    expect(m.code).toContain("ROADMAP.md");
  });

  it("counts a repository linked only from another org as linked, and numbers links within the map", () => {
    const a = proj("a"), other = proj("other");
    const inbound = link({ from: "other/x", fromPath: "/r/other", to: "acme/a", toPath: "/r/a" });
    const ps = Array.from({ length: MAX_BOXES + 2 }, (_, i) => proj(`q${String(i).padStart(2, "0")}`));
    const m = orgMap([a, ...ps], [a, other, ...ps], report([inbound]), pal);
    expect(m.edges).toHaveLength(1);
    expect(m.unlinked).toBe(MAX_BOXES + 2);
    expect(linkKey(inbound)).not.toBe(linkKey({ ...inbound, inferred: true }));
  });
});
