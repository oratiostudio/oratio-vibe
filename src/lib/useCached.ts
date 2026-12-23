import { createContext, useCallback, useContext, useEffect, useRef, useSyncExternalStore } from "react";
import { later, pages, RETURN_MS, type Entry, type LoadOptions } from "./cache";

const NOTHING: Entry<never> = { busy: false };

/** Set while reading by itself is paused: a page that is opened is read, one that is only looked at again is not. */
export const Paused = createContext(false);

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
