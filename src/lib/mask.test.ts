import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { CleanupHidden } from "../components/Cleanup";
import { McpSteps } from "../components/ConnectMcp";
import { BudgetLine } from "../components/CostPanel";
import { Detail } from "../components/Detail";
import { CodeTodos, Git, ManifestDraft, ProjectView, Worktrees } from "../components/ProjectView";
import { ChangedNote, HoldList, LedgerRows, Queue, RunnerJobs, SessionList } from "../components/RunView";
import { manifestNote } from "./adopter";
import { actionText } from "./board";
import { MCP_TOOLS, mcpToolFor } from "./mcpSetup";
import { TOOLS } from "./tool";
import type { Item, LedgerRow, Project, Session, WorktreeInfo } from "./types";

// Every piece of item text in these made-up fixtures says "llama", so one match is one leak.
const item = (id: string, o: Partial<Item> = {}): Item => ({
  id, text: "PX-03 — Feed the llama", rowId: "PX-03", state: "todo", kind: "checkbox", file: "docs/llama.md", line: 3, section: "Llama plan", refs: [7], tag: null, hash: "h", ...o,
});
const project = (o: Partial<Project> = {}) => ({
  path: "/r/vault", name: "vault", git: true, percent: 0, dirty: 0, worktrees: 1, lastCommitTs: 0, agentic: false, signals: [], sources: [], gh: "ok", remote: null,
  counts: { done: 0, partial: 0, todo: 1, blocked: 0 }, branch: "claude/feed-llama", defaultBranch: "main", manifest: { state: "absent" },
  items: [item("i1")], codeTodos: [item("c1", { text: "brush the llama", rowId: null, kind: "codeTodo", tag: "TODO", refs: [] })], codeTodoTotal: 1,
  prs: [{ number: 7, title: "Llama PR", branch: "claude/llama", isDraft: false, url: "u", updatedAt: "", author: "" }],
  branches: [{ name: "claude/llama", isDefault: false, current: false, ahead: 1, behind: 0, lastCommitTs: 0, lastSubject: "llama commit", status: "active", pr: 7, worktree: "/w/llama" }],
  queue: { ready: [{ id: "i1", hash: "h" }], onHold: [] }, leadPrompt: null, ledgers: [], ...o,
}) as unknown as Project;

const render = <P extends object>(c: FunctionComponent<P>, props: P) => renderToStaticMarkup(createElement(c, props));
/** Shown in full for a public repository, and without a trace of the item text when masked. */
const masks = (html: (masked: boolean) => string) => {
  expect(html(false)).toMatch(/llama/i);
  expect(html(true)).not.toMatch(/llama/i);
};
const sel = { sel: null, onSel: () => {} };

describe("Branches & PRs tab", () => {
  it("masks titles and branch names and keeps the number and counts", () => {
    masks((masked) => render(Git, { p: project(), masked, ...sel }));
    const html = render(Git, { p: project(), masked: true, ...sel });
    for (const t of ["#7", "Private item", "Private branch", "↑1 ↓0", "active"]) expect(html).toContain(t);
    expect(render(Git, { p: project({ gh: "error: llama" }), masked: true, ...sel })).not.toContain("llama");
  });
  it("masks the title, branch and author in the details of a pull request", () => {
    const p = project({ prs: [{ number: 7, title: "Llama PR", branch: "claude/llama", isDraft: true, url: "u", updatedAt: "", author: "robot-llama" }] });
    masks((masked) => render(Detail, { p, useGh: false, wts: [], sel: { t: "pr", n: 7 }, onSelect: () => {}, onClose: () => {}, masked }));
    expect(render(Detail, { p, useGh: false, wts: [], sel: { t: "pr", n: 7 }, onSelect: () => {}, onClose: () => {}, masked: true })).not.toContain("Author");
  });
});

describe("Worktrees tab", () => {
  const w = { path: "/w/llama", branch: "claude/llama", isMain: false, status: "SAFE", reasons: ["llama"], owner: "agent", dirty: 2, ahead: 1, behind: 0, lastCommitTs: 0, missing: false, ignoredFiles: [], live: null, pr: 7, prState: "open", items: ["i1"], ledgerRow: "llama row", evidence: { verdict: "unique-work", reasons: ["llama only here"] } } as WorktreeInfo;
  const tab = (masked: boolean) => render(Worktrees, { wts: { list: [w], liveError: "llama", live: false }, err: null, masked, ...sel });
  it("masks names, branches and reasons and keeps state and counts", () => {
    masks(tab);
    for (const t of ["Private worktree", "safe", "agent", "● 2", "#7", "Evidence:"]) expect(tab(true)).toContain(t);
    expect(render(Worktrees, { wts: null, err: "no branch claude/llama", masked: true, ...sel })).not.toContain("llama");
  });
  it("replaces the cleanup list with counts", () => {
    const html = render(CleanupHidden, { ready: 2, notOffered: 1 });
    expect(html).toContain("2 ready to clean up, 1 listed but not offered");
    expect(html).toContain("Hide private");
  });
});

describe("Code TODOs tab", () => {
  it("masks comment text and file, and the details opened from it", () => {
    masks((masked) => render(CodeTodos, { p: project(), masked, ...sel }));
    expect(render(CodeTodos, { p: project(), masked: true, ...sel })).toContain("Private item");
    masks((masked) => render(Detail, { p: project(), useGh: false, wts: [], sel: { t: "item", id: "c1" }, onSelect: () => {}, onClose: () => {}, masked }));
  });
});

describe("Hand to agent view", () => {
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  const rows: LedgerRow[] = [{ item: "Feed the llama", status: "unknown", rawStatus: "llama stuck", pr: 7, prState: "merged", note: "llama note" }];

  it("masks the queue and its checkbox names", () => {
    masks((masked) => render(Queue, { p: project(), useGh: false, onRefresh: () => {}, masked }));
    const html = render(Queue, { p: project(), useGh: false, onRefresh: () => {}, masked: true });
    expect(html).toContain('aria-label="Include: item 1, PX-03 — Private item"');
    expect(html).toContain("Approving still sends the real item text");
  });
  it("cannot approve before the pull requests were read", () => {
    const approve = (gh: string) => /<button[^>]*>(?:(?!<\/button>).)*Approve and copy prompt/.exec(render(Queue, { p: project({ gh }), useGh: false, onRefresh: () => {}, masked: false }))![0];
    const last = (html: string) => html.slice(html.lastIndexOf("<button"));
    expect(last(approve("unread"))).toContain("disabled");
    expect(last(approve("ok"))).not.toContain("disabled");
  });
  it("masks held items and drops the reason", () => {
    const p = project({ queue: { ready: [], onHold: [{ id: "i1", reason: "claimed by branch claude/llama" }, { id: "i1", reason: "llama", stale: true }] } });
    masks((masked) => render(HoldList, { p, included: new Set<string>(), onTake: () => {}, masked }));
  });
  it("masks sessions", () => {
    const sessions = [{ pid: 4, name: "feed the llama", status: "waiting", waitingFor: "llama approval", startedAtMs: 0 } as Session];
    masks((masked) => render(SessionList, { sessions, masked }));
    expect(render(SessionList, { sessions, masked: true })).toContain("waiting for you");
  });
  it("masks the run log, the runner's jobs and changed rows, keeping states", () => {
    masks((masked) => render(LedgerRows, { rows, costOn: false, prUrl: () => null, masked }));
    masks((masked) => render(RunnerJobs, { rows, price: null, masked }));
    masks((masked) => render(ChangedNote, { changed: [{ text: "Feed the llama" }], masked }));
    const html = render(LedgerRows, { rows, costOn: false, prUrl: () => null, masked: true });
    for (const t of ["Private item", "#7", "merged", "run log is out of date"]) expect(html).toContain(t);
  });
  it("masks costly items in the budget", () => {
    const merged = [1, 1, 1, 9].map((cost, n) => ({ ...rows[0], item: `llama ${n}`, status: "merged" as const, cost }));
    masks((masked) => render(BudgetLine, { projectPath: "/r/vault", ledger: null, rec: null, combined: merged, masked }));
  });
});

describe("details actions and the draft project file", () => {
  it("does not quote a path or branch when a launch fails", () => {
    const failed = { ok: false, text: "docs/llama.md: No such file or directory" };
    expect(actionText(failed, false)).toBe(failed.text);
    expect(actionText(failed, true)).toBe("That did not work.");
    expect(actionText({ ok: true, text: "Opened in VS Code" }, true)).toBe("Opened in VS Code");
  });
  it("does not draw the draft, which lists tracker file names", () => {
    masks((masked) => render(ManifestDraft, { draft: 'path = "docs/specs/llama.md"', masked }));
  });
});

describe("the command that connects a tool", () => {
  const steps = (o: Partial<Parameters<typeof McpSteps>[0]>) => render(McpSteps, { tool: "copilot", onTool: () => {}, setup: { command: "'copilot' 'mcp' 'add' '/r/llama'", cliFound: true }, error: null, masked: false, ...o });
  it("does not draw folder names, also not from a failure", () => {
    masks((masked) => steps({ masked }));
    masks((masked) => steps({ masked, setup: null, error: "/r/llama: not found" }));
    expect(steps({ masked: true })).toContain("Copy command");
    expect(steps({})).toContain("claude mcp remove project-explorer");
  });
  it("offers the five tools and says how each reads AGENTS.md", () => {
    expect(MCP_TOOLS.map((t) => t.name)).toEqual(["Claude Code", "Codex", "GitHub Copilot", "Grok Build", "Antigravity"]);
    for (const t of MCP_TOOLS) {
      const html = steps({ tool: t.id });
      expect(html).toContain(t.reads);
      expect(html.match(/<option/g)).toHaveLength(5);
      expect(t.reads).toContain("AGENTS.md");
    }
    expect(TOOLS.map((t) => mcpToolFor(t.id))).toEqual(["claude", "codex", "claude", "copilot", "grok", "antigravity"]);
  });
  it("marks a made-up path, and draws no command before there is one", () => {
    expect(steps({})).not.toContain("was not found");
    expect(steps({ setup: { command: "x", cliFound: false } })).toContain("was not found");
    expect(steps({ setup: null })).not.toContain("Copy command");
  });
  it("is part of the panel that sets a project up", () => {
    expect(render(ProjectView, { p: project(), onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false })).toContain("Connect the MCP server");
  });
});

describe("project header", () => {
  const page = (o: Partial<Project>, hidePrivate = true) => render(ProjectView, {
    p: project({ items: [], ...o }), onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false, hidePrivate,
  });
  const header = (html: string) => html.slice(html.indexOf("<header"), html.indexOf("</header>"));
  it("masks the branch and why a project file was refused", () => {
    expect(header(page({}))).toContain("private branch");
    expect(header(page({}))).not.toContain("llama");
    expect(header(page({ branch: "main" }))).toContain("⑂ main");
    const bad = { state: "invalid" as const, value: "unknown key llama" };
    expect(page({ manifest: bad })).not.toContain("llama");
    expect(manifestNote({ manifest: bad }, true)).not.toContain("llama");
  });
  it("leaves a public repository as it was", () => {
    const manifest = { state: "valid", value: { schema: 1, visibility: "public", trackers: [], links: [] } } as Project["manifest"];
    expect(header(page({ manifest }))).toContain("claude/feed-llama");
  });
});
