import { createElement, useState, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { CostView } from "../components/CostView";
import { TokenBudgetLine } from "../components/CostPanel";
import { ProjectList } from "../components/ProjectList";
import { ProjectView } from "../components/ProjectView";
import { useMoneyShare } from "../components/RunView";
import { TimelineView } from "../components/TimelineView";
import { confirmConsent, forgetCostData, setProjectCost } from "./cost";
import { FILTERS } from "./homeFilter";
import { setTokenBudget } from "./tokenBudget";
import type { Project } from "./types";
import { useRunData, type RunData } from "./useRunData";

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

/** Draws `step` again for each pass with the same hook state, as a later render of a mounted view would. */
function redraws<T>(passes: number, step: (pass: number) => T): T[] {
  const seen: T[] = [];
  render(function Harness() {
    const [pass, setPass] = useState(0);
    seen[pass] = step(pass);
    if (pass < passes - 1) setPass(pass + 1);
    return null;
  }, {});
  return seen;
}

describe("state held while a view stays mounted", () => {
  it("picks up a run log that a later scan finds, but keeps what was saved or typed", () => {
    const later = { ...project, ledgers: ["build-log/X_RUN.md"] };
    expect(redraws(2, (n) => useRunData(n ? later : project, false).path)).toEqual(["", "build-log/X_RUN.md"]);
    store.set("pe.run.ledger./r/a", "mine.md");
    expect(redraws(2, (n) => useRunData(n ? later : project, false).path)).toEqual(["mine.md", "mine.md"]);
    store.clear();
  });
  it("forgets a token budget deleted with the cost records", () => {
    setTokenBudget(localStorage, "/r/a", 5_000_000);
    const [before, after] = redraws(2, (n) => {
      if (n) forgetCostData(localStorage);
      return TokenBudgetLine({ projectPath: "/r/a", ledger: null, rec: null, combined: [] });
    });
    expect(renderToStaticMarkup(before)).not.toContain("not set");
    expect(renderToStaticMarkup(after)).toContain("not set");
    store.clear();
  });
  it("clears the dollar-limit share tick on leaving the view or losing the permission", () => {
    for (const [allowed, active] of [[true, false], [false, true]]) {
      const seen = redraws(4, (n) => {
        const [ticked, setTicked] = useMoneyShare(n === 2 ? allowed : true, n === 2 ? active : true);
        if (n === 0) setTicked(true);
        return ticked;
      });
      // ticked before; pass 2 withdraws it; still clear once allowed and shown again
      expect([seen[1], seen[3]]).toEqual([true, false]);
    }
  });
});

describe("project page tabs", () => {
  const html = render(ProjectView, { p: project, onBack: () => {}, onRefresh: () => {}, loading: false, useGh: false });
  it("has seven labelled tabs, no counts on them, and the Work views beneath with Board pressed", () => {
    const nav = /<nav[^>]*aria-label="Project tabs".*?<\/nav>/s.exec(html)![0];
    for (const t of ["Work", "Define", "Check", "Activity", "Safety", "Cost", "Advanced"]) expect(nav).toContain(t);
    const shown = [...nav.matchAll(/>([^<]+)/g)].map((m) => m[1]).join(" ");
    expect(shown).toContain("Work");
    for (const t of ["Spot checks", "Board", "("]) expect(shown).not.toContain(t);
    expect(html).toContain('role="group" aria-label="Work views"');
    expect(html).toContain('aria-pressed="true">Board</button>');
    expect(html).toContain('aria-pressed="false">Hand to agent (2)</button>');
  });
  it("says the next step above the tabs, here handing over what is ready", () => {
    expect(html).toContain('aria-label="Next step"');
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
    for (const t of ["What this project", "Cost tracking is off", "Turn on cost tracking…", "nothing to total yet", "Hand to agent", "Token budget", "needs a run log", "Review and allow…"]) expect(html).toContain(t);
    expect(view({ ...data, loaded: false })).not.toContain("nothing to total yet");
    const jobs = { parsed: true, rows: [{}] } as unknown as RunData["runner"];
    expect(view({ ...data, runner: jobs })).not.toContain("nothing to total yet");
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

describe("Projects filters", () => {
  it("names the attention filter Loose ends, apart from Landed's Needs a look, and describes each", () => {
    expect(FILTERS.map(([, l]) => l)).toEqual(["All projects", "🤖 Uses AI", "Loose ends", "Has a roadmap"]);
    const html = render(ProjectList, { hidePrivate: false, onShowAll: () => {}, onOpen: () => {}, scanning: false, slots: {}, groups: [] });
    for (const [, , d] of FILTERS) expect(html).toContain(`title="${d}"`);
    expect(html).not.toContain("Needs a look");
  });
});
