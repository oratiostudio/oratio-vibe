// Guidance notes: what the owner writes for the coding agent while it works (docs/specs/companion.md, section 7).
import { useEffect, useState } from "react";
import { HIDDEN_TEXT } from "./org";
import type { Item } from "./types";

export type NoteKind = "correction" | "next" | "stop";
/** The row a note is about: its row id or else its hash, as the tracker has it. */
export interface NoteItem { id: string; file: string; line: number }
export interface Note { id: string; project: string; kind: NoteKind; text: string; item: NoteItem | null; /** Seconds since 1970. */ created: number; done: number | null }
/** `open`: agents get the text too, not only the number and kinds. */
export interface NotesPage { notes: Note[]; open: boolean }

export const KINDS: { id: NoteKind; label: string }[] = [
  { id: "correction", label: "Correction" }, { id: "next", label: "Do this next" }, { id: "stop", label: "Stop this" },
];
/** The longest text of a note. The app checks it again. */
export const MAX_NOTE = 1000;

export const noteItem = (it: Pick<Item, "rowId" | "hash" | "file" | "line">): NoteItem => ({ id: it.rowId ?? it.hash, file: it.file, line: it.line });

/** Sent when a note was written, finished or deleted, in this window. */
export const NOTES_CHANGED = "pe-notes-changed";

/** A number that is another one after each change of a note: what shows notes, or what an agent gets, reads them again. */
export function useNoteChanges(): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    const more = () => setN((x) => x + 1);
    window.addEventListener(NOTES_CHANGED, more);
    return () => window.removeEventListener(NOTES_CHANGED, more);
  }, []);
  return n;
}

export interface NoteView { id: string; kind: string; text: string; /** The row it is about, or "". */ about: string; at: number }

/** Row ids and hashes can stand in more than one file, so the file has to be the same too. */
const sameItem = (a: NoteItem | null, b: NoteItem) => a?.id === b.id && a.file === b.file;

/** The open and the finished notes, or those of one item, as they may be shown. Masked, a note keeps its kind and time only. */
export function noteViews(notes: Note[], masked: boolean, item?: NoteItem): { open: NoteView[]; done: NoteView[] } {
  const view = (n: Note): NoteView => ({
    id: n.id,
    kind: KINDS.find((k) => k.id === n.kind)?.label ?? n.kind,
    text: masked ? HIDDEN_TEXT : n.text,
    about: masked || !n.item ? "" : `${n.item.id} · ${n.item.file}${n.item.line ? `:${n.item.line}` : ""}`,
    at: n.done ?? n.created,
  });
  const mine = item === undefined ? notes : notes.filter((n) => sameItem(n.item, item));
  return { open: mine.filter((n) => n.done === null).map(view), done: mine.filter((n) => n.done !== null).map(view) };
}

/** What the page can and cannot know. */
export const SEEN_TEXT = "The app cannot tell whether an agent has read a note. A running agent sees it the next time it asks; a session you start from now on is given the open notes.";

/** Whether agents get the text, in words. */
export const notesReach = (open: boolean): string => open
  ? "Coding agents get the text of open notes."
  : "Coding agents do not get the text: the repository is private, or not known to be public, and is not shared. A worktree of a private main checkout, of a bare repository or of a submodule needs a share even when it calls itself public. They are told how many notes are open, and of which kind.";
