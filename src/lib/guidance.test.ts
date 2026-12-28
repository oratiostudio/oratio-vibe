import { createElement, type FunctionComponent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { GuidanceNotes, NotesList } from "../components/GuidanceNotes";
import { Detail } from "../components/Detail";
import { shareCaption } from "./sharePrivate";
import { noteItem, notesReach, noteViews, SEEN_TEXT, type Note } from "./guidance";
import type { Project } from "./types";

// Every piece of text here says "llama", so one match is one leak.
const about = { id: "Q1", file: "llama.md", line: 3 };
const note = (id: string, more: Partial<Note> = {}): Note => ({ id, project: "/r/llama", kind: "correction", text: `${id} llama`, item: null, created: 100, done: null, ...more });
const notes = [note("a", { kind: "stop", item: about }), note("b", { kind: "next" }), note("c", { done: 200, item: about })];
const render = <P extends object>(c: FunctionComponent<P>, props: P) => renderToStaticMarkup(createElement(c, props));
const list = (masked: boolean, item?: typeof about) => render(NotesList, { ...noteViews(notes, masked, item), locked: masked, busy: false, onDone: () => {}, onDelete: () => {} });

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
const p = {
  path: "/r/vault", name: "vault", git: true, percent: 0, dirty: 0, worktrees: 1, lastCommitTs: 0, agentic: false, signals: [], sources: [], gh: "ok", remote: null,
  counts: { done: 0, partial: 0, todo: 1, blocked: 0 }, branch: "main", defaultBranch: "main", manifest: { state: "absent" }, codeTodos: [], codeTodoTotal: 0, prs: [], branches: [],
  items: [{ id: "i1", text: "Feed it", rowId: "Q1", state: "todo", kind: "checkbox", file: "ROADMAP.md", line: 3, section: "", refs: [], tag: null, hash: "h" }],
  queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
} as unknown as Project;

describe("guidance notes", () => {
  it("lists open notes with Done and Delete, and folds finished ones away", () => {
    const out = list(false);
    for (const t of ["Stop this", "Do this next", "a llama", "b llama", "Q1 · llama.md:3", "Finished notes (1)"]) expect(out).toContain(t);
    expect(out.match(/>Done</g)).toHaveLength(2);
    expect(out.match(/>Delete</g)).toHaveLength(3);
    expect(out).not.toMatch(/<details[^>]* open/);
  });
  it("shows an item its own notes only", () => {
    expect(noteViews(notes, false, about).open.map((n) => n.id)).toEqual(["a"]);
    expect(noteViews(notes, false, about).done.map((n) => n.id)).toEqual(["c"]);
    expect(noteViews(notes, false, { ...about, id: "Q2" })).toEqual({ open: [], done: [] });
    // the same row id in another file is another row
    expect(noteViews(notes, false, { ...about, file: "other.md" })).toEqual({ open: [], done: [] });
    const issue = note("d", { item: { id: "h", file: "GitHub issue #12", line: 0 } });
    expect(noteViews([issue], false).open[0].about).toBe("h · GitHub issue #12");
  });
  it("names an item by its row id, or else by its hash", () => {
    expect(noteItem({ rowId: "Q1", hash: "h", file: "R.md", line: 2 })).toEqual({ id: "Q1", file: "R.md", line: 2 });
    expect(noteItem({ rowId: null, hash: "h", file: "R.md", line: 2 }).id).toBe("h");
  });
  it("hides texts, items and files under Hide private", () => {
    expect(list(true)).not.toMatch(/llama|Q1/i);
    expect(list(true)).toContain("Private item");
    expect(list(true)).not.toMatch(/>(Done|Delete)</);
  });
  it("does not claim that a note was read, and says when the text is withheld", () => {
    expect(SEEN_TEXT).toContain("cannot tell whether an agent has read");
    expect(notesReach(false)).toContain("do not get the text");
  });
  it("says that the share switch also releases the notes", () => {
    for (const on of [true, false]) expect(shareCaption("private", on)).toContain("guidance notes");
    expect(shareCaption("public", false)).toContain("guidance notes");
  });
  it("renders in a browser without a form, and stands on the page of an item that is checked out", () => {
    const out = render(GuidanceNotes, { p, useGh: false, masked: false });
    expect(out).toContain("Notes are written in the desktop app.");
    expect(out).not.toContain("<textarea");
    const detail = (project: Project) => render(Detail, { p: project, useGh: false, wts: [], sel: { t: "item" as const, id: "i1" }, onSelect: () => {}, onClose: () => {} });
    expect(detail(p)).toContain("Notes on this item");
    expect(detail({ ...p, remoteOnly: true } as Project)).not.toContain("Notes on this item");
  });
});
