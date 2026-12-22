import { createElement, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import css from "../styles.css?raw";
import { Card, Home } from "../components/Home";
import { PickButton } from "../components/ui";
import { focusPicked, scopeOf, togglePick, type Pick } from "./homeFilter";
import { maskLog, type LogEntry } from "./programme";
import type { Item, Programme, Project, State } from "./types";
import type { Slot } from "./useProjects";

// Primer imports CSS, which the node test environment cannot load
vi.mock("@primer/react", () => {
  const Box = ({ children }: { children?: ReactNode }) => createElement("div", null, children);
  return {
    Button: Box, Checkbox: Box, Flash: Box, Label: Box, TextInput: Box,
    FormControl: Object.assign(Box, { Label: Box, Caption: Box }),
    Select: Object.assign(Box, { Option: Box }),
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
const pressed = (html: string) => [...html.matchAll(/aria-pressed="true" aria-label="Show only ([^"]+)"/g)].map((m) => m[1]);

describe("Home order", () => {
  it("puts the snapshot, groups and cards above Needs you and Running now, with no second project list", () => {
    const html = render(null);
    const at = ['aria-label="Snapshot"', 'aria-label="Project groups"', 'class="grid"', 'aria-label="Needs you"', 'class="lead"', "Running now"].map((s) => html.lastIndexOf(s));
    expect(at.every((x) => x >= 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
    expect(html).not.toContain('aria-label="Projects"');
    expect(html).not.toContain("Showing");
    expect(pressed(html)).toEqual([]);
  });
});

describe("Home filter", () => {
  it("shows only a group's cards and work items, and says so", () => {
    const html = render({ kind: "group", name: "Fruit" });
    expect(pressed(html)).toEqual(["Fruit"]);
    expect(html).toContain("Showing <b>Fruit</b>");
    expect(html).toContain("Show all");
    expect(heading(html)).toBe("2 things need you in Fruit");
    for (const s of ["apple underway", "berry review", 'aria-label="Open berry"']) expect(html).toContain(s);
    for (const s of ["cherry", "Sign the far form"]) expect(html).not.toContain(s);
  });
  it("shows only a repository's card and work items", () => {
    const html = render({ kind: "repo", path: berry.path });
    expect(pressed(html)).toEqual(["berry"]);
    expect(heading(html)).toBe("1 thing needs you in berry");
    expect(html).toContain("berry underway");
    for (const s of ["apple underway", "apple review", 'aria-label="Open apple"', "Sign the far form"]) expect(html).not.toContain(s);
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
  it("moves focus to the pressed toggle when the filter is cleared", () => {
    const focus = vi.fn(), querySelector = vi.fn(() => ({ focus }));
    focusPicked({ querySelector } as unknown as ParentNode);
    expect(querySelector).toHaveBeenCalledWith('.pick[aria-pressed="true"]');
    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
    expect(() => focusPicked(null)).not.toThrow();
  });
  it("ignores a group or repository that has gone", () => {
    for (const pick of [{ kind: "group", name: "Deleted" }, { kind: "repo", path: "/r/gone" }] as Pick[]) {
      expect(scopeOf(pick, groups, slotsOf(apple))).toBeNull();
      const html = render(pick);
      expect(html).not.toContain("Showing");
      expect(heading(html)).toBe("4 things need you");
    }
  });
  it("removes the filter when the selection is clicked again, and switches otherwise", () => {
    const g: Pick = { kind: "group", name: "Fruit" }, r: Pick = { kind: "repo", path: apple.path };
    expect(togglePick(null, g)).toEqual(g);
    expect(togglePick(g, { ...g })).toBeNull();
    expect(togglePick(r, { ...r })).toBeNull();
    expect(togglePick(g, r)).toEqual(r);
  });
});

describe("repository card", () => {
  it("keeps tooltips and controls above the card-wide filter hit area", () => {
    expect(css).toMatch(/\.pickable \[title\][^{]*\{[^}]*z-index: 1/);
  });
  type El = ReactElement<{ children?: ReactNode; onClick?: () => void; onPick?: () => void }>;
  const find = (node: ReactNode, match: (e: El) => boolean): El[] =>
    Array.isArray(node) ? node.flatMap((n) => find(n, match)) : isValidElement(node) ? [...(match(node as El) ? [node as El] : []), ...find((node as El).props.children, match)] : [];

  it("filters on the card and opens only from Open", () => {
    const onPick = vi.fn(), onOpen = vi.fn();
    const card = Card({ p: apple, warnings: [], selected: false, onPick, onOpen });
    find(card, (e) => e.type === PickButton)[0].props.onPick!();
    expect([onPick.mock.calls.length, onOpen.mock.calls.length]).toEqual([1, 0]);
    find(card, (e) => e.type === "button")[0].props.onClick!();
    expect([onPick.mock.calls.length, onOpen.mock.calls.length]).toEqual([1, 1]);
  });
});
