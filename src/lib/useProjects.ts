import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { Found, Project } from "./types";
import { shouldRescan } from "./rescan";

export interface Slot { data?: Project; loading: boolean; error?: string }

const ROOT_KEY = "pe.root";
const GH_KEY = "pe.gh";

export function useProjects() {
  const [home, setHome] = useState("");
  const [root, setRootState] = useState<string>(() => localStorage.getItem(ROOT_KEY) ?? "");
  const [useGh, setUseGhState] = useState<boolean>(() => localStorage.getItem(GH_KEY) !== "0");
  const [found, setFound] = useState<Found[]>([]);
  const [slots, setSlots] = useState<Record<string, Slot>>({});
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useRef(0);
  const lastScan = useRef(0);
  const busy = useRef(false);
  const foundRef = useRef<Found[]>([]);
  foundRef.current = found;
  const ghRef = useRef(useGh);
  ghRef.current = useGh;

  const scanOne = useCallback(async (path: string, gh: boolean) => {
    setSlots((s) => ({ ...s, [path]: { ...s[path], loading: true } }));
    try {
      const data = await api.scan(path, gh);
      setSlots((s) => ({ ...s, [path]: { data, loading: false } }));
    } catch (e) {
      setSlots((s) => ({ ...s, [path]: { ...s[path], loading: false, error: String((e as Error)?.message ?? e) } }));
    }
  }, []);

  const scan = useCallback(async (rootDir: string, gh: boolean) => {
    const id = ++run.current;
    setScanning(true); setError(null); busy.current = true;
    try {
      const list = await api.discover(rootDir);
      if (id !== run.current) return;
      setFound(list);
      setSlots(Object.fromEntries(list.map((f) => [f.path, { loading: true }])));
      // a few at a time, so cards fill in as they finish
      const queue = [...list];
      await Promise.all(Array.from({ length: 4 }, async () => {
        for (let f = queue.shift(); f; f = queue.shift()) { if (id !== run.current) return; await scanOne(f.path, gh); }
      }));
    } catch (e) {
      if (id === run.current) setError(String((e as Error)?.message ?? e));
    } finally {
      if (id === run.current) { setScanning(false); busy.current = false; lastScan.current = Date.now(); }
    }
  }, [scanOne]);

  // Re-read every known project in place (no discovery, no blanking of cards) when the window comes back, at most every 30 s.
  useEffect(() => {
    const onBack = () => {
      if (!shouldRescan(lastScan.current, Date.now(), busy.current, document.hidden)) return;
      const list = [...foundRef.current];
      if (!list.length) return;
      busy.current = true; lastScan.current = Date.now();
      Promise.all(Array.from({ length: 4 }, async () => {
        for (let f = list.shift(); f; f = list.shift()) await scanOne(f.path, ghRef.current);
      })).finally(() => { busy.current = false; lastScan.current = Date.now(); });
    };
    const onVis = () => { if (!document.hidden) onBack(); };
    window.addEventListener("focus", onBack);
    document.addEventListener("visibilitychange", onVis);
    return () => { window.removeEventListener("focus", onBack); document.removeEventListener("visibilitychange", onVis); };
  }, [scanOne]);

  useEffect(() => {
    (async () => {
      const h = await api.homeDir();
      setHome(h);
      const r = root || `${h}/GitHub`;
      if (!root) setRootState(r);
      scan(r, useGh);
    })();
    // first load only
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const setRoot = (r: string) => { setRootState(r); localStorage.setItem(ROOT_KEY, r); };
  const setUseGh = (v: boolean) => { setUseGhState(v); localStorage.setItem(GH_KEY, v ? "1" : "0"); };

  return {
    home, root, setRoot, useGh, setUseGh, found, slots, scanning, error,
    rescan: (r?: string) => scan(r ?? root, useGh),
    refresh: (path: string) => scanOne(path, useGh),
  };
}
