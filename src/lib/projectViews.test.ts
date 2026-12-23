import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { CostView } from "../components/CostView";
import { Home } from "../components/Home";
import { ProjectView } from "../components/ProjectView";
import { TimelineView } from "../components/TimelineView";
import { confirmConsent, setProjectCost } from "./cost";
import { FILTERS } from "./homeFilter";
import type { Project } from "./types";
import type { RunData } from "./useRunData";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k),
  key: (i: number) => [...store.keys()][i] ?? null, get length() { return store.size; },
});

const project = {
  path: "/r/a", name: "a", git: true, percent: 0, dirty: 0, worktrees: 1, lastCommitTs: 0, agentic: false, signals: [], sources: [], gh: "ok", remote: null,
  counts: { done: 0, partial: 0, todo: 1, blocked: 0 }, branch: "main", defaultBranch: "main", manifest: { state: "absent" }, items: [], codeTodos: [], codeTodoTotal: 0,
  prs: [], branches: [], queue: { ready: [{ id: "i1", hash: "h" }, { id: "i2", hash: "h" }], onHold: [] }, leadPrompt: null, ledgers: [], tracked: [],
} as unknown as Project;

const render = <P extends object>(c: FunctionComponent<P>, props: P) => renderToStaticMarkup(createElement(c, props));

describe("project page tabs", () => {
  const html = render(ProjectView, { p: project, themeTick: 0, onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false });
  it("has four labelled tabs, no counts on them, and the Plan views beneath with Board pressed", () => {
    const nav = /<nav[^>]*aria-label="Project tabs".*?<\/nav>/s.exec(html)![0];
    for (const t of ["Plan", "Activity", "Cost", "Advanced"]) expect(nav).toContain(t);
    for (const t of ["Safety", "Board", "("]) expect(nav.replace(/<[^>]*>/g, "")).not.toContain(t);
    expect(html).toContain('role="group" aria-label="Plan views"');
    expect(html).toContain('aria-pressed="true">Board</button>');
    expect(html).toContain('aria-pressed="false">Hand to agent (2)</button>');
  });
  it("keeps what is ready to hand over visible above the tabs", () => {
    expect(html).toContain("2 ready to hand to an agent");
  });
});

describe("Cost view", () => {
  const data = {
    rec: null, setRec: () => {}, ledger: null, runner: null, runnerErr: null, price: null, err: null, path: "", setPath: () => {}, busy: false, loaded: true,
    load: async () => {}, costOn: false, costChanged: () => {}, combined: [], warn: null,
  } as RunData;
  const view = (d: RunData) => render(CostView, { path: "/r/a", data: d, useGh: false, masked: false, onHand: () => {} });
  it("says what it shows and how to turn it on when there is nothing yet", () => {
    const html = view(data);
    for (const t of ["What this project", "Cost tracking is off", "Turn on cost tracking…", "nothing to total yet", "Hand to agent", "Token budget", "needs a run log", "its own permission"]) expect(html).toContain(t);
    expect(view({ ...data, loaded: false })).not.toContain("nothing to total yet");
  });
  it("carries the cost marker once cost tracking is on", () => {
    confirmConsent(localStorage);
    setProjectCost(localStorage, "/r/a", true);
    const html = view({ ...data, costOn: true });
    expect(html).toContain("Cost data on");
    expect(html).toContain("Budget:");
    expect(html).not.toContain("Cost tracking is off");
    store.clear();
  });
});

describe("Timeline on a project page", () => {
  it("has no project picker", () => {
    const html = render(TimelineView, { project, useGh: false, hidePrivate: false });
    expect(html).toContain("Timeline</h2>");
    expect(html).not.toContain("<select");
  });
});

describe("Home filters", () => {
  it("names the attention filter Loose ends, apart from Landed's Needs a look, and describes each", () => {
    expect(FILTERS.map(([, l]) => l)).toEqual(["All", "🤖 Uses AI", "Loose ends", "Has a roadmap"]);
    const html = render(Home, { onPick: () => {}, onOpen: () => {}, scanning: false, slots: {}, programmes: { list: [], error: null, save: async () => true, reload: () => {} } });
    for (const [, , d] of FILTERS) expect(html).toContain(`title="${d}"`);
    expect(html).not.toContain("Needs a look");
  });
});
