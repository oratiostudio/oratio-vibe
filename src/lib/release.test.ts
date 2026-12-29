import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ReleaseBody, ReleaseView } from "../components/ReleaseView";
import { GROUPS, viewsOf } from "./projectTabs";
import { NOTES_MAX, releaseNotes, tried, unplaced, versions, type Rollback } from "./release";
import type { Item, Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const item = (id: string, state: Item["state"], line: number, more: Partial<Item> = {}): Item =>
  ({ id, rowId: id, text: `${id} llama`, state, kind: "checkbox", file: "ROADMAP.md", line, section: "", refs: [], ...more }) as Item;
const project = (more: Partial<Project> = {}): Project => ({
  name: "p", path: "/p",
  items: [
    item("R1", "done", 1, { text: "R1 llama <b> a\\b (owner: llama-ann) (milestone: llama-v1)", doneWhen: "llama works" }),
    item("R2", "todo", 2, { doneWhen: "llama runs" }),
    item("R3", "done", 5),
    item("R4", "blocked", 6),
    item("T1", "todo", 1, { kind: "codeTodo", file: "a.rs" }),
  ],
  planned: { R1: { milestone: "llama-v1" }, R2: { milestone: "llama-v1" } },
  cuts: { "ROADMAP.md": 4 },
  ...more,
}) as Project;
const nothing = () => {};
const rollback: Rollback = { file: "ROLLBACK.md", unread: null, text: "llama revert", cut: true, template: "" };
const html = (p: Project, masked = false, r: Rollback = rollback) =>
  renderToStaticMarkup(createElement(ReleaseBody, {
    p, masked, onItem: nothing, rollback: { value: r },
    marks: { value: { items: { R1: { state: "fail", at: "2026-12-01T00:00:00Z" } }, goals: {}, unsure: false } },
    quality: { value: { kind: "web", file: null, unread: null, others: 0, template: "x", checks: [{ id: "WEB-SEC1", area: "security", text: "Served over HTTPS.", said: "missing", note: null, cut: false, line: null }] } },
  }));

describe("the Release page", () => {
  it("takes its versions from the cut line and the milestones", () => {
    const got = versions(project());
    expect(got.map((v) => [v.name, v.items.map((i) => i.id)])).toEqual([[null, ["R1", "R2"]], ["llama-v1", ["R2", "R1"]]]);
    expect(unplaced(project(), got[1])).toBe(1);
    expect(unplaced(project({ cuts: { "other.md": 1 } }), got[0])).toBe(2);
    expect(versions(project({ cuts: {}, planned: { R1: { owner: "a" } } }))).toEqual([]);
  });
  it("drafts notes from the done items, escaped and without who and when", () => {
    const [first] = versions(project());
    expect(releaseNotes(project(), first)).toBe("## First release\n\n- R1 llama \\<b\\> a\\\\b\n");
    expect(releaseNotes(project(), { ...first, items: [first.items[1]] })).toBeNull();
    const many = releaseNotes(project(), { ...first, items: Array.from({ length: NOTES_MAX + 2 }, (_, n) => item(`M${n}`, "done", n)) })!;
    expect(many).toContain("- and 2 more");
    expect(many).not.toContain(`M${NOTES_MAX} `);
  });
  it("takes a long title whole, so that no owner is left half in it", () => {
    const [first] = versions(project());
    const long = item("L", "done", 1, { text: "L short (owner: llama-…", fullText: "L **long** `code` (owner: llama-ann) end" });
    expect(releaseNotes(project(), { ...first, items: [long] })).toContain("- L long code end\n");
    expect(releaseNotes(project(), { ...first, items: [item("C", "done", 1, { text: "C cut (owner: llama-…" })] })).toContain("- C cut\n");
  });
  it("leaves the cells of owner and milestone columns out of the notes", () => {
    const p = project({ planned: { R1: { owner: "llama-ann", milestone: "llama-v1" } } });
    const row = item("R1", "done", 1, { text: "Export — llama-ann — llama-v1" });
    expect(releaseNotes(p, { key: "cut", name: null, items: [row] })).toContain("- Export\n");
  });
  it("says when a version holds nothing, and what is not read of a repository that is not checked out", () => {
    expect(html(project({ cuts: { "ROADMAP.md": 1 }, planned: {} }))).toContain("This version holds no item");
    const remote = html(project({ remoteOnly: true, cuts: {}, planned: {} } as Partial<Project>));
    expect(remote).toContain("milestones are not read here");
    expect(remote).not.toContain("Give rows a milestone");
  });
  it("says when nothing is done and when a repository is not checked out", () => {
    expect(html(project({ items: [item("R2", "todo", 2)] }))).toContain("No item of this version is done yet");
    expect(html(project({ remoteOnly: true } as Partial<Project>))).toContain("Not read.");
  });
  it("sorts the items by what was marked", () => {
    const items = [item("A", "done", 1, { doneWhen: "x" }), item("B", "done", 2, { doneWhen: "x…" }), item("C", "todo", 3), item("D", "todo", 4, { doneWhen: "x" })];
    const t = tried(items, { items: { A: { state: "changed" } }, goals: {}, unsure: false });
    expect([t.changed, t.unmarkable, t.noCheck, t.untried].map((l) => l.map((i) => i.id))).toEqual([["A"], ["B"], ["C"], ["D"]]);
  });
  it("shows what it holds, the checks, the notes and how to roll back", () => {
    const out = html(project());
    for (const t of ["First release (above the cut line)", "llama-v1", "What it holds", "Done (1)", "Not done (1)", "Failed (1)", "0 of 2 items are marked as passed", "Not tried (1)", "0 of 1 checks are ticked", "WEB-SEC1", "Served over HTTPS.", "Copy release notes", "llama revert", "Shortened: ROLLBACK.md says more"]) expect(out).toContain(t);
    expect(out).not.toContain("Copy the template below");
  });
  it("hides the project's text", () => {
    const out = html(project(), true);
    expect(out).not.toContain("llama");
    expect(out).toContain("Milestone 1");
    expect(out).not.toContain("Copy release notes");
  });
  it("says what is missing", () => {
    const out = html(project({ cuts: {}, planned: {} }), false, { file: null, unread: null, text: null, cut: false, template: "# How to roll back\n" });
    expect(out).toContain("No version is written down");
    expect(out).toContain("The project has no rollback file");
    expect(out).toContain("Copy template");
    expect(html(project(), false, { ...rollback, unread: "link", text: null, cut: false })).toContain("ROLLBACK.md was not read: it is a link");
  });
  it("is a view under Plan", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("release");
    const out = renderToStaticMarkup(createElement(ReleaseView, { p: project(), masked: false, onItem: nothing }));
    expect(out).toContain("releases, tags, publishes and runs nothing");
  });
});
