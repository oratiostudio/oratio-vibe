// What the watcher in the app sends (crates/project-watch), and how the window takes it in.
import type { GithubLook } from "./checks";
import type { Found, Project } from "./types";
import type { Work } from "./work";

export interface Slot { data?: Project; loading: boolean; error?: string }

export interface WatchList { generation: number; root: string; useGh: boolean; found: Found[] | null; error: string | null; /** GitHub is not asked by itself until then. */ githubWait: number | null; /** Nothing is read by itself. */ paused: boolean; /** The folder is searched, or will be. */ searching: boolean }
export interface WatchUpdate {
  generation: number; path: string;
  /** Absent when it is as in the update before. */
  project?: Project;
  error: string | null;
  /** When it was last read, kept up to date only while `error` is set. */
  readAt: number | null;
  waiting: boolean;
  githubAt: number | null; githubError: string | null;
  github: GithubLook | null;
  /** When what landed was last saved by itself, and why it could not be. */
  recordedAt: number | null; recordError: string | null;
}
export type WatchEvent = ({ kind: "list" } & WatchList) | ({ kind: "project" } & WatchUpdate) | ({ kind: "work" } & Work);
export interface Snapshot { list: WatchList | null; projects: WatchUpdate[]; work: Work | null }

/** How a project's last looks went. Apart from the slots, so that a new age does not redraw what is made from the projects. */
export interface Note { error: string | null; readAt: number | null; githubAt: number | null; githubError: string | null; github: GithubLook | null; /** When what landed was last saved by itself. */ recordedAt?: number | null; recordError?: string | null }

export interface Watched {
  generation: number;
  root: string;
  useGh: boolean;
  found: Found[];
  slots: Record<string, Slot>;
  notes: Record<string, Note>;
  /** A read of the whole folder is under way: at the start, and after Scan or a change of the folder or the switch. */
  scanning: boolean;
  error: string | null;
  githubWait: number | null;
  paused: boolean;
  /** The folder was never searched, and is not going to be before the owner asks. */
  unread: boolean;
  /** Null until it was read for this folder. */
  work: Work | null;
}

/** Neither read nor going to be, nor failed: it was found just before a pause. */
export const notRead = (s: Slot): boolean => !s.data && !s.loading && !s.error;

export const NOTHING: Watched = { generation: 0, root: "", useGh: false, found: [], slots: {}, notes: {}, scanning: true, error: null, githubWait: null, paused: false, unread: false, work: null };

export type Action = WatchEvent | { kind: "scan"; root: string } | { kind: "failed"; error: string };

const settled = (s: Watched): Watched => (s.scanning && !Object.values(s.slots).some((x) => x.loading) ? { ...s, scanning: false } : s);

function takeList(s: Watched, l: WatchList): Watched {
  if (l.generation < s.generation) return s;
  const kept = l.root === s.root ? s : { ...s, slots: {}, notes: {}, found: [], work: null };
  const next = { ...kept, generation: l.generation, root: l.root, useGh: l.useGh, error: l.error, githubWait: l.githubWait, paused: l.paused, unread: !l.found && !l.error && !l.searching };
  // not searched yet, or the search failed: what is there stays
  if (!l.found) return { ...next, scanning: !l.error && l.searching };
  const paths = l.found.map((f) => f.path);
  const same = paths.length === Object.keys(kept.slots).length && paths.every((p) => kept.slots[p]);
  const pick = <T,>(all: Record<string, T>, make?: () => T) => Object.fromEntries(paths.flatMap((p) => (all[p] ? [[p, all[p]]] : make ? [[p, make()]] : [])));
  return settled({ ...next, found: l.found, slots: same ? kept.slots : pick(kept.slots, () => ({ loading: true })), notes: same ? kept.notes : pick(kept.notes) });
}

function takeProject(s: Watched, u: WatchUpdate): Watched {
  const old = s.slots[u.path];
  if (u.generation < s.generation || !old) return s;
  const data = u.project ?? old.data;
  const slot: Slot = { data, loading: u.waiting, error: data ? undefined : u.error ?? undefined };
  const sameSlot = slot.data === old.data && slot.loading === old.loading && slot.error === old.error;
  const note: Note = { error: u.error, readAt: u.readAt, githubAt: u.githubAt, githubError: u.githubError, github: u.github, recordedAt: u.recordedAt, recordError: u.recordError };
  return settled({ ...s, slots: sameSlot ? s.slots : { ...s.slots, [u.path]: slot }, notes: { ...s.notes, [u.path]: note } });
}

export function take(s: Watched, a: Action): Watched {
  switch (a.kind) {
    case "list": return takeList(s, a);
    case "project": return takeProject(s, a);
    case "work": return a.generation < s.generation ? s : { ...s, work: a };
    // said at once, before the watcher answers
    case "scan": return {
      ...s, scanning: true, error: null, unread: false,
      slots: a.root === s.root ? Object.fromEntries(Object.entries(s.slots).map(([p, x]) => [p, { ...x, loading: true }])) : {},
      notes: a.root === s.root ? s.notes : {},
      work: a.root === s.root ? s.work : null,
    };
    case "failed": return { ...s, scanning: false, error: a.error };
  }
}

export interface SavedSettings { state: "saved" | "missing" | "damaged"; settings: { root: string; useGh: boolean } | null }

/** What the window kept before there was a settings file, and whether it has handed that over. */
export interface Before { root: string | null; gh: string | null; handed: boolean }

export const UNREADABLE = "The saved folder and the GitHub PRs switch could not be read. GitHub PRs is off: check both above.";

/**
 * What to watch when nothing usable is saved. Only a window that has never handed over its values may turn GitHub on: a
 * settings file that is damaged, or gone since, leaves it off.
 */
export function firstSettings(state: "missing" | "damaged", before: Before, home: string): { root: string; useGh: boolean; note: string | null } {
  const root = before.root || `${home}/GitHub`;
  if (state === "missing" && !before.handed) return { root, useGh: before.gh !== "0", note: null };
  return { root, useGh: false, note: UNREADABLE };
}
