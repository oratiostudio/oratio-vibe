import { createContext, useCallback, useContext, useEffect, useRef, useSyncExternalStore } from "react";
import { later, pages, RETURN_MS, type Entry, type LoadOptions } from "./cache";

const NOTHING: Entry<never> = { busy: false };

/** Set while reading by itself is paused: a page that is opened is read, one that is only looked at again is not. */
export const Paused = createContext(false);

let shown = true;
const waiting = new Set<() => void>();

/** What the app says of its window: not every system tells the page that it is hidden. */
export function setShown(on: boolean) {
  shown = on;
  waiting.forEach((f) => f());
}

const onVisibility = (f: () => void) => {
  waiting.add(f);
  document.addEventListener("visibilitychange", f);
  return () => { waiting.delete(f); document.removeEventListener("visibilitychange", f); };
};
const unseen = () => !shown || document.hidden;

export interface Repeat { stop: () => void; hold: (on: boolean) => void }

/** Runs `read` now and `ms` after each end. While it is held only the run under way ends, and the next one follows the hold. */
export function repeat(read: () => Promise<unknown>, ms: number, held: boolean): Repeat {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false, running = false;
  const next = () => { if (!stopped && !held && !running) timer = setTimeout(run, ms); };
  const run = () => { running = true; void read().catch(() => {}).finally(() => { running = false; next(); }); };
  run();
  return {
    stop: () => { stopped = true; clearTimeout(timer); },
    hold: (on) => {
      if (on === held) return;
      held = on;
      clearTimeout(timer);
      if (!on && !stopped && !running) run();
    },
  };
}

/**
 * What a view asks again and again while it is open: not in a pause, and not while the window is hidden. `begin` gives the
 * read, which has to check `live()` before it keeps an answer, or null when there is nothing to ask.
 */
export function useRepeat(begin: (live: () => boolean) => (() => Promise<unknown>) | null, ms: number, on: unknown[]) {
  const paused = useContext(Paused);
  const held = useSyncExternalStore(onVisibility, unseen, () => false) || paused;
  const latest = useRef(held);
  latest.current = held;
  const loop = useRef<Repeat | null>(null);
  useEffect(() => {
    let live = true;
    const read = begin(() => live);
    loop.current = read && repeat(read, ms, latest.current);
    return () => { live = false; loop.current?.stop(); loop.current = null; };
  }, on); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { loop.current?.hold(held); }, [held]);
}

/** Run `check` shortly after the window comes back, when the watcher has had its turn. */
export function useOnReturn(check: () => void) {
  const latest = useRef(check);
  latest.current = check;
  const paused = useContext(Paused);
  useEffect(() => {
    if (paused) return;
    const soon = later(() => latest.current(), RETURN_MS);
    const f = () => { if (!document.hidden) soon.ask(); };
    window.addEventListener("focus", f);
    document.addEventListener("visibilitychange", f);
    return () => { soon.cancel(); window.removeEventListener("focus", f); document.removeEventListener("visibilitychange", f); };
  }, [paused]);
}

/**
 * The last answer for `key`, shown at once. It is read again in the background only when it is older than its lifetime,
 * the scan shows a change, or a refresh asked for it, and only while `active`. A null key reads nothing.
 */
export function useCached<T>(key: string | null, { active = true, ...o }: LoadOptions<T> & { active?: boolean }) {
  useSyncExternalStore(pages.subscribe, pages.version, pages.version);
  const options = useRef<LoadOptions<T>>(o);
  options.current = o;
  const check = () => {
    if (!key || !active) return;
    const { scope, stamp, lifetime } = options.current;
    if (pages.due(key, scope, stamp, lifetime)) void pages.load(key, options.current);
  };
  useEffect(check, [key, o.stamp, o.lifetime, active, pages.epochOf(o.scope)]); // eslint-disable-line react-hooks/exhaustive-deps
  useOnReturn(check);
  const refresh = useCallback(() => { if (key) void pages.load(key, { ...options.current, force: true }); }, [key]);
  const entry = (key ? pages.get<T>(key) : undefined) ?? (NOTHING as Entry<T>);
  return { entry, refresh };
}
