import { createElement, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import css from "../styles.css?raw";
import { Home } from "../components/Home";
import { Programmes } from "../components/Programmes";
import { Card, ProjectList } from "../components/ProjectList";
import { Unanswered } from "../components/Unanswered";
import { looseEnds, needsAttention } from "./format";
import { focusFilter, pickKey, pickOf, scopeOf, type Filter, type Pick } from "./homeFilter";
import { maskLog, type LogEntry } from "./programme";
import type { Item, Programme, Project, State } from "./types";
import type { Slot } from "./useProjects";

// Primer imports CSS, which the node test environment cannot load
vi.mock("@primer/react", () => {
  const Box = ({ children }: { children?: ReactNode }) => createElement("div", null, children);
  return {
    Button: Box, Checkbox: Box, Flash: Box, Label: Box, TextInput: Box,
    FormControl: Object.assign(Box, { Label: Box, Caption: Box }),
    Select: Object.assign(Box, { Option: Box, OptGroup: Box }),
    SegmentedControl: Object.assign(Box, { Button: Box }),
  };
});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });

const item = (text: string, state: State): Item => ({ id: "i0", text, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: text, rowId: null });
const proj = (name: string, o: Partial<Project> = {}) => ({
  path: `/r/${name}`, name, git: true, agentic: false, signals: [], items: [item(`${name} underway`, "partial")], counts: { done: 0, partial: 1, todo: 0, blocked: 0 }, percent: 50,
  prs: [{ number: 1, title: `${name} review`, branch: "b", isDraft: false, url: "u", updatedAt: "", author: "me" }], branches: [], dirty: 0, gh: "ok",
  remote: null, lastCommitTs: 0, queue: { ready: [], onHold: [] }, ledgers: [], manifest: { state: "absent" }, tracked: [], ...o,
}) as unknown as Project;
const slotsOf = (...ps: Project[]): Record<string, Slot> => Object.fromEntries(ps.map((p) => [p.path, { data: p, loading: false }]));

const apple = proj("apple"), berry = proj("berry"), cherry = proj("cherry");
const far = proj("far", { path: "remote:o/far", git: false, remoteOnly: true, prs: [], tracked: [{ kind: "owner", item: item("Sign the far form", "todo") }] });
const groups: Programme[] = [{ name: "Fruit", projects: [apple.path, berry.path], budgetUsd: null }];

const render = (pick: Pick | null, over: Partial<Parameters<typeof Home>[0]> = {}) =>
  renderToStaticMarkup(createElement(Home, {
    pick, onPick: () => {}, onOpen: () => {}, scanning: false, slots: slotsOf(apple, berry, cherry), needSlots: slotsOf(apple, berry, cherry, far),
    programmes: { list: groups, error: null, save: async () => true, reload: () => {} }, ...over,
  }));
const heading = (html: string) => /<h1[^>]*>(.*?)<\/h1>/.exec(html)![1];
const list = (over: Partial<Parameters<typeof ProjectList>[0]> = {}) =>
  renderToStaticMarkup(createElement(ProjectList, { hidePrivate: false, slots: slotsOf(apple, berry, cherry), groups, scanning: false, onShowAll: () => {}, onOpen: () => {}, ...over }));
const opens = (html: string) => [...html.matchAll(/aria-label="Open ([^"]+)"/g)].map((m) => m[1]).sort();

describe("Home, Program and Projects", () => {
  it("says when a repository of the group is not in the scan", () => {
    const one = [{ name: "Half", projects: [apple.path, "/r/gone"], budgetUsd: null }];
    expect(list({ groups: one, group: "Half" })).toContain("1 repository of Half is not checked out in this scan.");
    expect(list({ groups: one, group: "Half", scanning: true })).not.toContain("not checked out");
    expect(list()).not.toContain("not checked out");
  });
  it("keeps Home to Needs you and Running now", () => {
    const html = render(null);
    const at = ['class="lead"', 'aria-label="Needs you"', "Running now"].map((s) => html.lastIndexOf(s));
    expect(at.every((x) => x >= 0)).toBe(true);
    expect([...at].sort((x, y) => x - y)).toEqual(at);
    for (const s of ['aria-label="Project groups"', 'class="card']) expect(html).not.toContain(s);
  });
  it("shows only groups on Program", () => {
    const html = renderToStaticMarkup(createElement(Programmes, { slots: slotsOf(apple, berry, cherry), list: groups, error: null, onSave: async () => true, onShow: () => {}, onOpen: () => {} }));
    expect(html).toContain('aria-label="See the projects in Fruit"');
    expect(html).toContain("2 of 2 projects found");
    expect(opens(html)).toEqual([]);
  });
  it("shows every project on Projects and no groups", () => {
    const html = list();
    expect(opens(html)).toEqual(["apple", "berry", "cherry"]);
    for (const s of ["Fruit", "Showing", 'aria-label="Project groups"']) expect(html).not.toContain(s);
  });
  it("shows a group's projects when it was opened from Program, with a way back, and all when the group has gone", () => {
    const html = list({ group: "Fruit" });
    expect(opens(html)).toEqual(["apple", "berry"]);
    expect(html).toContain("Showing <b>Fruit</b>");
    expect(html).toContain("Show all");
    expect(opens(list({ group: "Deleted" }))).toEqual(["apple", "berry", "cherry"]);
  });
  it("reads a menu choice back as the same selection", () => {
    for (const p of [null, { kind: "group", name: "repo:a b" }, { kind: "repo", path: "/r/group:x" }] as (Pick | null)[]) expect(pickOf(pickKey(p))).toEqual(p);
  });
});

describe("Home filter", () => {
  it("shows only a group's work items, and says so", () => {
    const html = render({ kind: "group", name: "Fruit" });
    expect(heading(html)).toBe("2 things need you in Fruit");
    for (const s of ["apple review", "berry review", 'aria-label="apple: 1 to review. Show the list"', 'aria-label="Items in progress: 2. Show the list"']) expect(html).toContain(s);
    for (const s of ['aria-label="cherry:', "cherry review", "Sign the far form"]) expect(html).not.toContain(s);
  });
  it("shows only a repository's work items", () => {
    const html = render({ kind: "repo", path: berry.path });
    expect(heading(html)).toBe("1 thing needs you in berry");
    expect(html).toContain('aria-label="Items in progress: 1. Show the list"');
    for (const s of ['aria-label="apple:', "apple review", "Sign the far form"]) expect(html).not.toContain(s);
  });
  it("takes a repository that is not checked out only when the group lists it", () => {
    const list = [{ ...groups[0], projects: [...groups[0].projects, far.path] }];
    const html = render({ kind: "group", name: "Fruit" }, { programmes: { list, error: null, save: async () => true, reload: () => {} } });
    expect(html).toContain("Sign the far form");
    expect(heading(html)).toBe("3 things need you in Fruit");
  });
  it("speaks only about the selection when it is empty", () => {
    const quiet = proj("quiet", { prs: [], items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 } });
    const slots = slotsOf(apple, quiet);
    const html = render({ kind: "repo", path: quiet.path }, { slots, needSlots: slots, remoteMissed: 1 });
    expect(heading(html)).toBe("Nothing needs you in quiet");
    expect(html).toContain("Nothing needs you in quiet: no open decisions");
    expect(html).toContain("Nothing is marked in progress in quiet.");
    expect(html).toContain("could not be read or was left unread");
    expect(html).not.toContain("Nothing needs you: no");
  });
  it("does not claim zero for members that were not read or are still being scanned", () => {
    const quiet = proj("quiet", { prs: [] });
    const list = [{ name: "Half", projects: [quiet.path, "/r/gone"], budgetUsd: null }];
    const over = { slots: slotsOf(quiet), needSlots: slotsOf(quiet), programmes: { list, error: null, save: async () => true, reload: () => {} } };
    const html = render({ kind: "group", name: "Half" }, over);
    expect(heading(html)).toBe("Not everything in Half has been read");
    expect(html).toContain("1 repository in Half is not in what was read.");
    const scanning = render({ kind: "group", name: "Half" }, { ...over, scanning: true });
    expect(heading(scanning)).toBe("Checking what needs you in Half");
    expect(scanning).toContain("Still scanning.");
  });
  it("keeps Hide private in a filtered view", () => {
    const html = render({ kind: "group", name: "Fruit" }, { hidePrivate: true });
    expect(html).not.toContain("apple underway");
    expect(html).not.toContain("apple review");
  });
  it("masks private text in a group's decision and blocker log under Hide private", () => {
    const open = proj("open", { manifest: { state: "valid", value: { visibility: "public" } } as unknown as Project["manifest"] });
    const log: LogEntry[] = [apple.path, open.path, "/r/unknown"].map((path) => ({ project: "p", path, kind: "blocked", text: "secret plan", ageSecs: null, source: "roadmap" }));
    const projects = { [apple.path]: apple, [open.path]: open };
    expect(maskLog(log, projects, true).map((e) => e.text === "secret plan")).toEqual([false, true, false]);
    expect(maskLog(log, projects, false).every((e) => e.text === "secret plan")).toBe(true);
  });
  it("does not claim nothing is in progress for a member that is not checked out", () => {
    const busy = proj("busy", { path: "remote:o/busy", git: false, remoteOnly: true, prs: [] });
    const list = [{ name: "Away", projects: [busy.path], budgetUsd: null }];
    const html = render({ kind: "group", name: "Away" }, { needSlots: slotsOf(apple, busy), programmes: { list, error: null, save: async () => true, reload: () => {} } });
    expect(html).toContain("Nothing in progress in what has been read of Away.");
    expect(html).not.toContain("Nothing is marked in progress");
  });
  it("ignores a group or repository that has gone", () => {
    for (const pick of [{ kind: "group", name: "Deleted" }, { kind: "repo", path: "/r/gone" }] as Pick[]) {
      expect(scopeOf(pick, groups, slotsOf(apple))).toBeNull();
      const html = render(pick);
      expect(heading(html)).toBe("4 things need you");
    }
  });
});

describe("repository card", () => {
  it("keeps tooltips and controls above the card-wide hit area", () => {
    expect(css).toMatch(/\.pickable \[title\][^{]*\{[^}]*z-index: 1/);
  });
  type El = ReactElement<{ children?: ReactNode; onClick?: () => void }>;
  const find = (node: ReactNode, match: (e: El) => boolean): El[] =>
    Array.isArray(node) ? node.flatMap((n) => find(n, match)) : isValidElement(node) ? [...(match(node as El) ? [node as El] : []), ...find((node as El).props.children, match)] : [];

  it("opens the project from one button that covers the card", () => {
    const onOpen = vi.fn();
    const buttons = find(Card({ p: apple, warnings: [], onOpen }), (e) => e.type === "button");
    expect(buttons).toHaveLength(1);
    buttons[0].props.onClick!();
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(css).toMatch(/\.opens::after \{[^}]*inset: 0/);
  });
});

const branch = (status: string, pr: number | null) => ({ name: "x", status, pr });

describe("Loose ends reasons", () => {
  it("says why, and agrees with needsAttention", () => {
    const p = proj("loose", { dirty: 2, counts: { done: 0, partial: 0, todo: 0, blocked: 3 }, branches: [branch("active", null), branch("active", 4), branch("merged", null)] as unknown as Project["branches"] });
    expect(looseEnds(p)).toEqual(["3 blocked", "2 uncommitted", "1 branch with no pull request"]);
    expect(needsAttention(p)).toBe(true);
    const two = proj("two", { branches: [branch("active", null), branch("active", null)] as unknown as Project["branches"] });
    expect(looseEnds(two)).toEqual(["2 branches with no pull request"]);
  });
  it("counts no branch when GitHub was not read, and is empty for a tidy project", () => {
    for (const p of [proj("unasked", { gh: "off", branches: [branch("active", null)] as unknown as Project["branches"] }), proj("tidy")]) {
      expect(looseEnds(p)).toEqual([]);
      expect(needsAttention(p)).toBe(false);
    }
  });
});

describe("card status pills", () => {
  const card = (p: Project) => renderToStaticMarkup(createElement(Card, { p, warnings: [], onOpen: () => {} }));
  // the to-do list and the "about" list, one after the other
  const statuses = (html: string) => { const all = [...html.matchAll(/<ul class="statuses"[^>]*>(.*?)<\/ul>/g)].map((m) => m[1]); return all.length ? all.join("") : undefined; };

  it("shows each status that applies, in words with a hidden glyph, with the reason as visible text", () => {
    const list = statuses(card(proj("all", { agentic: true, dirty: 2 })))!;
    for (const s of ["Has a roadmap", "Loose ends", "2 uncommitted", '<span aria-hidden="true">⚑', '<span aria-hidden="true">☰']) expect(list).toContain(s);
    expect(list).not.toMatch(/<button|tabindex|role="button"/i);
    expect(list.match(/<li/g)).toHaveLength(3);
  });
  it("has the same four parts whatever applies, so neighbouring cards line up", () => {
    const bare = proj("bare", { items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 } });
    for (const p of [bare, proj("all", { agentic: true, dirty: 2 })]) {
      expect([...card(p).matchAll(/class="(card-top|card-status|card-work|foot)"/g)].map((m) => m[1])).toEqual(["card-top", "card-status", "card-work", "foot"]);
    }
    expect(css).toMatch(/\.projects > \.card \{[^}]*grid-row: span 4; grid-template-rows: subgrid/);
  });
  it("shows none that does not apply, and no empty list", () => {
    const none = card(proj("bare", { items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 } }));
    expect(statuses(none)).toBeUndefined();
    for (const s of ["Loose ends", "Has a roadmap", "AI agents"]) expect(none).not.toContain(s);
  });
  it("never repeats the blocked count in the to-do list, as the count labels show it", () => {
    const counts = { done: 0, partial: 0, todo: 0, blocked: 3 };
    expect(statuses(card(proj("only", { counts, items: [] })))).toBeUndefined();
    const both = statuses(card(proj("both", { counts, dirty: 2 })))!;
    expect(both).toContain("2 uncommitted");
    expect(both).not.toContain("3 blocked");
  });
  it("opens the project from its name, with no separate Open button", () => {
    const html = card(proj("p"));
    expect(html).toContain('aria-label="Open p"');
    expect(html).not.toContain(">Open</button>");
  });
  it("keeps the agent badge on a project that has no roadmap", () => {
    const html = card(proj("bare", { agentic: true, signals: [".claude/"], items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 } }));
    expect(html).toContain("No roadmap");
    expect(html).toContain("Uses AI agents");
  });
  it("does not repeat the uncommitted count in the footer", () => {
    expect(card(proj("dirty", { dirty: 2 }))).not.toContain("2 changed");
  });
});

describe("Show menu", () => {
  it("offers the four choices and no button row", () => {
    const html = list();
    expect(html).toContain("Show: ");
    for (const s of ["All projects", "Uses AI", "Loose ends", "Has a roadmap"]) expect(html).toContain(s);
    expect(html).not.toContain("Clear filter");
  });
  it("names the filter that matches nothing and offers the way back", () => {
    const html = list({ initialFilter: "attention" });
    expect(html).toContain("No project matches “Loose ends”.");
    expect(html.match(/Clear filter/g)).toHaveLength(1);
    expect(list({ group: "Fruit", initialFilter: "agentic" })).toContain("No repository in Fruit matches “🤖 Uses AI”.");
  });
  it("keeps the way back when the filter matches something, and moves focus to the menu", () => {
    const html = list({ initialFilter: "roadmap" });
    expect(html).toContain("Clear filter");
    expect(html).not.toContain("matches “");
    const focus = vi.fn(), querySelector = vi.fn(() => ({ focus }));
    focusFilter({ querySelector } as unknown as ParentNode);
    expect(querySelector).toHaveBeenCalledWith("#project-show");
    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
  });
  it("keeps only the cards the chosen filter matches", () => {
    const none = { items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 } };
    const ps = [
      proj("agent", { ...none, agentic: true }),
      proj("listed"),
      proj("stuck", { ...none, counts: { done: 0, partial: 0, todo: 0, blocked: 3 } }),
      proj("unsaved", { ...none, dirty: 1 }),
      proj("unraised", { ...none, branches: [branch("active", null)] as unknown as Project["branches"] }),
      proj("tidy", none),
    ];
    const slots = slotsOf(...ps);
    const shown = (initialFilter: Filter) =>
      [...list({ slots, initialFilter }).matchAll(/aria-label="Open ([^"]+)"/g)].map((m) => m[1]).sort();
    expect(shown("all")).toEqual(["agent", "listed", "stuck", "tidy", "unraised", "unsaved"]);
    expect(shown("agentic")).toEqual(["agent"]);
    expect(shown("roadmap")).toEqual(["listed"]);
    expect(shown("attention")).toEqual(["stuck", "unraised", "unsaved"]);
  });
});

describe("an unfinished survey", () => {
  const open = proj("open", { unanswered: 3, remote: null });
  const done = proj("done", { unanswered: 0 });
  const slots = slotsOf(open, done);
  it("is flagged on the card and on Home with a way to the next question, and only where one is open", () => {
    for (const html of [list({ slots }), render(null, { slots, needSlots: slots })]) {
      expect(html).toContain("3 questions unanswered");
      expect(html.match(/Answer the next one/g)).toHaveLength(1);
    }
    expect(list({ slots: slotsOf(done) })).not.toContain("unanswered");
    expect(render(null, { slots: slotsOf(done), needSlots: slotsOf(done) })).not.toContain("Unfinished questions");
  });
  it("shows on the project page, with the failed read said for that project only", () => {
    const flag = (p: Project, masked = false, failed: string | null = null) => renderToStaticMarkup(createElement(Unanswered, { p, masked, failed, onAsk: () => {} }));
    expect(flag(open)).toContain("3 questions unanswered");
    expect(flag(open)).not.toContain("could not be read");
    expect(flag(open, false, open.path)).toContain("could not be read");
    expect(flag(open, true)).not.toContain("Answer the next one");
    expect(flag(done)).toBe("");
  });
  it("keeps the number and the button back for a private project under Hide private", () => {
    for (const html of [list({ slots, hidePrivate: true }), render(null, { slots, needSlots: slots, hidePrivate: true })]) {
      expect(html).toContain("Questions unanswered");
      expect(html).not.toContain("3 questions");
      expect(html).not.toContain("Answer the next one");
    }
  });
});
