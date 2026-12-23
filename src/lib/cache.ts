// The one cache of what the pages read: the last answer for each page and project, held in memory and lost on quit.
// It is for display only. Approving a run, the hand-off, cleanup, exports and the run snapshot call the app directly and
// never read from here.
import type { Project } from "./types";

/** How long an answer is shown before it is read again. A full GitHub read of one project takes about 36 calls, so ten
 *  minutes keeps a project you keep returning to near 220 calls an hour, well inside GitHub's 5,000. */
export const LIFETIME_MS = 10 * 60_000;
/** While something is in motion (an open pull request, checks still running) its state is worth less for as long. */
export const MOVING_MS = 2 * 60_000;
/** After a failed or partial read: soon, but not on every visit, so a rate limit is not made worse. */
export const RETRY_MS = 2 * 60_000;
/** Local git only, so no calls are at stake: the gap the window-focus rescan already uses. */
export const LOCAL_MS = 30_000;
export const MAX_ENTRIES = 200;

export type Problem = "failed" | "partial";

/** How old an answer the app may reuse (0: read again), and whether to read again what it saved on disk too. */
export interface Ask { maxAgeMs: number; fresh: boolean }
export interface Result<T> { value: T; readAt?: number; problem?: Problem }

export interface Entry<T> {
  value?: T;
  /** When `value` was read. */
  at?: number;
  /** The last read failed or was partial. */
  problem?: Problem;
  /** `value` is itself only part of an answer. */
  incomplete?: boolean;
  error?: string;
  busy: boolean;
  /** The read running was asked for by a button, not by the app. */
  asked?: boolean;
}

export interface LoadOptions<T> {
  /** The project, so that a refresh of it reaches all its pages. */
  scope: string;
  /** What the scan saw: when it changes, the answer is out of date. */
  stamp: string;
  lifetime?: number;
  /** Refresh and Read again: read now, whatever is held. */
  force?: boolean;
  read: (ask: Ask) => Promise<Result<T>>;
  /** How a background read joins what is shown, such as keeping older pages. */
  merge?: (shown: T, next: T) => T;
}

interface Held {
  entry: Entry<unknown>;
  scope: string;
  seq: number;
  pending?: { done: Promise<void>; stamp: string; epoch: number };
  tried?: { at: number; stamp: string; epoch: number };
}

export function createCache(now: () => number = Date.now, max = MAX_ENTRIES) {
  const held = new Map<string, Held>();
  const listeners = new Set<() => void>();
  // raised by a refresh or a switch: everything read before it is out of date
  let epoch = 0;
  const floors = new Map<string, { epoch: number; at: number }>();
  let all = { epoch: 0, at: 0 };
  let version = 0;
  const floor = (scope: string) => {
    const own = floors.get(scope);
    return own && own.epoch > all.epoch ? own : all;
  };
  const changed = () => { version++; listeners.forEach((f) => f()); };
  const trim = () => {
    for (const [key, h] of held) {
      if (held.size <= max) break;
      if (!h.pending) held.delete(key);
    }
  };

  function due(key: string, scope: string, stamp: string, lifetime = LIFETIME_MS): boolean {
    const h = held.get(key);
    if (!h) return true;
    const since = floor(scope).epoch;
    if (h.pending) return h.pending.stamp !== stamp || h.pending.epoch < since;
    const t = h.tried;
    if (!t || t.stamp !== stamp || t.epoch < since) return true;
    const { at, problem } = h.entry;
    return now() - (problem || at === undefined ? t.at : at) >= (problem ? RETRY_MS : lifetime);
  }

  function load<T>(key: string, { scope, stamp, lifetime = LIFETIME_MS, force, read, merge }: LoadOptions<T>): Promise<void> {
    const since = floor(scope);
    let h = held.get(key);
    // single flight: a second caller takes the read that is already running
    if (h?.pending && !force && h.pending.stamp === stamp && h.pending.epoch >= since.epoch) return h.pending.done;
    h ??= { entry: { busy: false }, scope, seq: 0 };
    held.delete(key);
    held.set(key, h);
    const mine = ++h.seq;
    const started = { stamp, epoch };
    // never read since a refresh or a switch: what was saved on disk is read again too
    const fresh = !!force || (since.epoch > 0 && !(h.tried && h.tried.epoch >= since.epoch));
    const maxAgeMs = force ? 0 : since.epoch > 0 ? Math.min(lifetime, Math.max(0, now() - since.at)) : lifetime;
    const target = h;
    // an answer that is late, for an older request or a dropped entry, changes nothing
    const current = () => target.seq === mine && held.get(key) === target;
    const finish = (entry: Entry<unknown>) => {
      target.entry = entry;
      target.tried = { at: now(), ...started };
      target.pending = undefined;
      changed();
      trim();
    };
    target.entry = { ...target.entry, busy: true, asked: force };
    const done = new Promise<Result<T>>((resolve) => resolve(read({ maxAgeMs, fresh }))).then(
      (res) => {
        if (!current()) return;
        const old = target.entry as Entry<T>;
        // a failed or partial refresh keeps the older, whole answer and says so
        if (res.problem && old.value !== undefined && !old.incomplete) return finish({ value: old.value, at: old.at, problem: res.problem, busy: false });
        const value = merge && !force && old.value !== undefined ? merge(old.value, res.value) : res.value;
        finish({ value, at: res.readAt ?? now(), problem: res.problem, incomplete: !!res.problem, busy: false });
      },
      (e) => {
        if (!current()) return;
        const { value, at, incomplete } = target.entry;
        finish({ value, at, incomplete, problem: "failed", error: String(e?.message ?? e), busy: false });
      },
    );
    target.pending = { done, ...started };
    changed();
    return done;
  }

  return {
    due,
    load,
    get: <T,>(key: string) => held.get(key)?.entry as Entry<T> | undefined,
    /** Change the value held, as when an older page or a row's files arrive. */
    update<T>(key: string, f: (value: T) => T) {
      const h = held.get(key);
      if (h?.entry.value === undefined) return;
      h.entry = { ...h.entry, value: f(h.entry.value as T) };
      changed();
    },
    /** A project was refreshed: its pages stay on screen and are read again. */
    expire(scope: string) {
      floors.set(scope, { epoch: ++epoch, at: now() });
      changed();
    },
    /** The folder or the GitHub switch changed: nothing held is kept, and the next reads are fresh. */
    clear() {
      all = { epoch: ++epoch, at: now() };
      floors.clear();
      held.clear();
      changed();
    },
    subscribe: (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; },
    version: () => version,
    size: () => held.size,
    epochOf: (scope: string) => floor(scope).epoch,
  };
}

export type Cache = ReturnType<typeof createCache>;
export const pages = createCache();

/** What GitHub said about itself in an answer, as a problem with the read. */
export const githubProblem = (github: string): Problem | undefined =>
  github === "partial" ? "partial" : github.startsWith("error") ? "failed" : undefined;

const repo = (p: Project) => [p.head, p.branch, p.defaultBranch, p.lastCommitTs, p.remote, p.branches, p.prs];
const items = (p: Project) => (p.items ?? []).map((i) => [i.id, i.state, i.hash]);

/** Changes when a scan shows commits, branches, pull requests, uncommitted files or task items that differ. */
export const pageStamp = (p: Project) => JSON.stringify([repo(p), p.dirty, p.worktrees, p.sources, items(p)]);
/** For what landed: an uncommitted file cannot change it, so it does not ask GitHub again. */
export const landedStamp = (p: Project) => JSON.stringify([repo(p), items(p)]);

/** "updated 2 min ago". */
export function agoText(at: number, now: number): string {
  const min = Math.floor((now - at) / 60_000);
  if (min < 1) return "updated just now";
  if (min < 60) return `updated ${min} min ago`;
  const h = Math.floor(min / 60);
  return h < 24 ? `updated ${h} h ago` : `updated ${Math.floor(h / 24)} d ago`;
}

/** Said politely. It carries no age, so it is announced once and not every minute. */
export function statusText(e: Pick<Entry<unknown>, "value" | "problem" | "incomplete" | "busy" | "asked">): string {
  if (e.busy) return e.asked ? "Updating…" : "";
  if (!e.problem || e.value === undefined) return "";
  const what = e.problem === "failed" ? "The last refresh failed" : "The last refresh was only partial";
  return e.incomplete ? (e.problem === "failed" ? "The read failed; what is shown is not complete." : "Only part could be read.") : `${what}; what is shown is from before it.`;
}
