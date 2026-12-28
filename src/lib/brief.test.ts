import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { BriefBody } from "../components/BriefView";
import { Detail } from "../components/Detail";
import { PromptText } from "../components/PromptPreview";
import { ProjectView } from "../components/ProjectView";
import { partViews, type Brief } from "./brief";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const brief: Brief = {
  withheld: false,
  purpose: { text: "Track the llama", cut: true, file: "docs/llama.md", line: 3 }, users: { text: "Llama farmers", cut: false, file: "docs/llama.md", line: 7 }, notFor: null,
  goals: [{ id: "G1", text: "Fast llama", check: "llama under 1 s", file: "GOALS-llama.md", line: 4 }, { id: "G2", text: "Calm llama", check: null, file: "GOALS-llama.md", line: 5 }],
  decisions: [{ id: "D1", text: "Which llama?", answer: "the old llama", file: "DECISIONS.md", line: 9 }], risks: [],
  leftOut: { goals: 4, decisions: 1, risks: 0, files: 0, unnamed: 2, atLeast: false },
  missing: ["notFor"], notChecked: ["risks"], sources: ["docs/llama.md"], unread: ["big-llama.md"],
};
const render = <P extends object>(c: FunctionComponent<P>, props: P) => renderToStaticMarkup(createElement(c, props));
const html = (masked: boolean, open = true) => render(BriefBody, { page: { brief, open }, masked });

describe("the project brief view", () => {
  it("shows each part, where it was read and what is missing", () => {
    for (const t of ["Track the llama", "docs/llama.md:3", "Shortened", "Llama farmers", "G1", "llama under 1 s", "not written down", "Proposed: the old llama", "DECISIONS.md:9", "4 more are in the files", "1 more is in the files", "are left out: 2", "big-llama.md"]) expect(html(false)).toContain(t);
    const none = Object.fromEntries(partViews(brief, false).map((v) => [v.id, v.none]));
    expect(none).toMatchObject({ purpose: null, notFor: "Not written down.", risks: "Could not be told from the files that were read." });
    expect(partViews({ ...brief, notChecked: [] }, false).find((v) => v.id === "risks")!.none).toBe("None are open.");
  });
  it("says whether agents get it", () => {
    expect(html(false, true)).toContain("Coding agents get this text.");
    expect(html(false, false)).toContain("Coding agents do not get this text");
  });
  it("hides texts and file names under Hide private and keeps ids and counts", () => {
    expect(html(true)).not.toMatch(/llama|DECISIONS\.md/i);
    for (const t of ["Private item", "G1", "D1", "4 more are in the files", "Not written down.", "Withheld from agents"]) expect(html(true, false)).toContain(t);
  });
  it("is in Plan for every project", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("brief");
  });
});

describe("the preview of a prompt", () => {
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
  const p = {
    path: "/r/vault", name: "vault", git: true, percent: 0, dirty: 0, worktrees: 1, lastCommitTs: 0, agentic: false, signals: [], sources: [], gh: "ok", remote: null,
    counts: { done: 0, partial: 0, todo: 1, blocked: 0 }, branch: "main", defaultBranch: "main", manifest: { state: "absent" }, codeTodos: [], codeTodoTotal: 0, prs: [], branches: [],
    items: [{ id: "i1", text: "Feed it", rowId: "Q1", state: "todo", kind: "checkbox", file: "ROADMAP.md", line: 3, section: "", refs: [], tag: null, hash: "h" }],
    queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
  } as unknown as Project;
  const SUMMARY = "review exactly what the agent receives</summary>";

  it("shows the prompt as it is, and nothing of it under Hide private", () => {
    const shown = { prompt: "Feed the llama <b>\nBRIEF" };
    expect(render(PromptText, { shown, masked: false })).toContain("Feed the llama &lt;b&gt;\nBRIEF");
    const masked = render(PromptText, { shown, masked: true });
    expect(masked).not.toMatch(/llama/i);
    expect(masked).toContain("Starting it still sends the real text");
    expect(render(PromptText, { shown: "no llama", masked: true })).not.toContain("llama");
  });
  it("stands closed beside the buttons that start an item, a worktree and Plan next", () => {
    const wt = { path: "/w/a", branch: "a", isMain: false, status: "SAFE", reasons: [], owner: "agent", dirty: 0, ahead: 0, behind: 0, lastCommitTs: 0, missing: false, ignoredFiles: [], live: null, pr: null, prState: null, items: ["i1"], ledgerRow: null };
    const detail = (sel: Parameters<typeof Detail>[0]["sel"]) => render(Detail, { p, useGh: false, wts: [wt], sel, onSelect: () => {}, onClose: () => {} });
    for (const out of [detail({ t: "item", id: "i1" }), detail({ t: "worktree", path: "/w/a" }), render(ProjectView, { p, onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false })]) {
      expect(out).toContain(SUMMARY);
      expect(out).not.toMatch(/<details[^>]*promptpreview[^>]* open/);
    }
  });
  it("is not offered for a repository that is not checked out", () => {
    const remote = { ...p, path: "remote:o/r", remoteOnly: true } as Project;
    expect(render(Detail, { p: remote, useGh: false, wts: [], sel: { t: "item", id: "i1" }, onSelect: () => {}, onClose: () => {} })).not.toContain(SUMMARY);
    expect(render(ProjectView, { p: remote, onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false })).not.toContain(SUMMARY);
  });
});
