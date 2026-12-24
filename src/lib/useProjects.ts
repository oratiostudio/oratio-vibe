import { useCallback, useEffect, useReducer, useState } from "react";
import { api, isDesktop } from "./api";
import { firstSettings, NOTHING, take, type Action, type Slot, type WatchUpdate } from "./watch";

export type { Slot };

const ROOT_KEY = "pe.root";
const GH_KEY = "pe.gh";
const HANDED_KEY = "pe.handed";

const said = (e: unknown) => String((e as Error)?.message ?? e);

/** In a browser there is no watcher: the sample data is read once, as if it had been sent. */
async function readSample(root: string, useGh: boolean, send: (a: Action) => void, generation: number) {
  send({ kind: "list", generation, root, useGh, found: null, error: null, githubWait: null, paused: false, searching: true });
  try {
    const found = await api.discover();
    send({ kind: "list", generation, root, useGh, found, error: null, githubWait: null, paused: false, searching: true });
    const queue = [...found];
    await Promise.all(Array.from({ length: 4 }, async () => {
      for (let f = queue.shift(); f; f = queue.shift()) {
        const u: WatchUpdate = { generation, path: f.path, error: null, readAt: Date.now(), waiting: false, githubAt: null, githubError: null, github: null, recordedAt: null, recordError: null };
        await api.scan(f.path).then((project) => send({ kind: "project", ...u, project }), (e) => send({ kind: "project", ...u, error: said(e) }));
      }
    }));
  } catch (e) {
    send({ kind: "failed", error: said(e) });
  }
}

/** Every project in the watched folder. The app's watcher keeps them up to date; nothing here asks on a timer. */
export function useProjects() {
  const [s, send] = useReducer(take, NOTHING);
  // why the choice could not be read or kept
  const [note, setNote] = useState<string | null>(null);
  /** How often the owner asked for everything: that is read in a pause as well. */
  const [clicks, setClicks] = useState(0);

  const watch = useCallback(async (root: string, useGh: boolean, byItself = false) => {
    if (!byItself) send({ kind: "scan", root });
    if (!isDesktop) return readSample(root, useGh, send, 0);
    try {
      const unsaved = await api.watch(root, useGh, byItself);
      setNote(unsaved && `The folder and the GitHub PRs switch could not be saved for next time: ${unsaved}`);
      if (unsaved) return;
      // the folder stays here too, for when the file is damaged; the switch does not
      localStorage.setItem(ROOT_KEY, root);
      localStorage.setItem(HANDED_KEY, "1");
      localStorage.removeItem(GH_KEY);
    } catch (e) {
      send({ kind: "failed", error: said(e) });
    }
  }, []);

  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    // Until the snapshot is taken in, events wait: one that came first must not be replaced by the older state in it.
    let held: Action[] | null = isDesktop ? [] : null;
    const take = (a: Action) => { if (live) send(a); };
    const heard = (a: Action) => { if (held) held.push(a); else take(a); };
    const release = () => { const all = held ?? []; held = null; all.forEach(take); };
    (async () => {
      const home = await api.homeDir();
      const before = { root: localStorage.getItem(ROOT_KEY), gh: localStorage.getItem(GH_KEY), handed: localStorage.getItem(HANDED_KEY) !== null };
      if (!isDesktop) { const f = firstSettings("missing", before, home); await readSample(f.root, f.useGh, take, 0); return; }
      // listen first, then ask what is known: nothing sent in between is missed
      stop = await api.onWatch(heard);
      if (!live) { stop(); return; }
      const saved = await api.settings();
      if (!live) return;
      if (saved.state !== "saved") {
        const f = firstSettings(saved.state, before, home);
        await watch(f.root, f.useGh, true);
        if (live && f.note) setNote(f.note);
      } else localStorage.setItem(HANDED_KEY, "1");
      const known = await api.watchSnapshot();
      if (known.list) take({ kind: "list", ...known.list });
      known.projects.forEach((u) => take({ kind: "project", ...u }));
      if (known.work) take({ kind: "work", ...known.work });
      release();
    })().catch((e) => { take({ kind: "failed", error: said(e) }); release(); });
    return () => { live = false; stop?.(); };
  }, [watch]);

  return {
    root: s.root, useGh: s.useGh, found: s.found, slots: s.slots, notes: s.notes, scanning: s.scanning, error: s.error ?? note, /** The search itself failed: a choice that could not be saved is no such thing. */ failed: s.error !== null, clicks, githubWait: s.githubWait, paused: s.paused, unread: s.unread, work: s.work,
    /** Watch this folder; the one already watched is read again. */
    scan: (root: string) => { setClicks((n) => n + 1); return watch(root, s.useGh); },
    setUseGh: (on: boolean) => { setClicks((n) => n + 1); return watch(s.root, on); },
    resume: () => api.pause(false).then((unsaved) => setNote(unsaved && `The app reads by itself again, but that could not be saved for next time: ${unsaved}`), (e) => setNote(said(e))),
    refresh: (path: string) => (isDesktop ? api.watchRefresh(path).catch(() => {}) : watch(s.root, s.useGh)),
  };
}
