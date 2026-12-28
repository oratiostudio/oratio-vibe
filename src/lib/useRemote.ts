import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import { titleOf } from "./format";
import type { Project } from "./types";
import type { Slot } from "./useProjects";

export interface Remote {
  /** Orgs opted in. Empty until the person turns one on. */
  orgs: string[];
  setOrg: (org: string, on: boolean) => void;
  /** Repositories linked to but not checked out, read through gh. */
  projects: Project[];
  /** How many could not be read (they stay placeholders) and how many were left for the cap. */
  unreadable: number;
  skipped: number;
  /** Set while an answer is awaited, or when asking failed, so nothing is claimed about these repositories. */
  state?: RemoteState;
}

export type RemoteState = "reading" | "failed";

/** What was asked, and whether the answer came. */
export interface Asked { of: string; orgs: string[]; failed: boolean }

/** What decides which repositories are asked about. Anything else in a project changes often, and does not make the answer old. */
export const askedOf = (local: Project[]): string => JSON.stringify(local.map((p) => {
  const cited = [...p.items, ...(p.tracked ?? []).map((t) => t.item)].flatMap((i) => titleOf(i).match(/[\w-]+\/[\w.-]+(?=#\d)/g) ?? []);
  return [p.path, p.remote, p.manifest, [...new Set(cited)].sort()];
}));

/** Whether a Scan, or an org switched on, came after what was answered last. */
export const byOwner = (last: { clicks: number; orgs: string[] }, clicks: number, orgs: string[]): boolean =>
  last.clicks !== clicks || last.orgs !== orgs;

/** How often the repositories are asked about again. The app keeps what it read for 10 minutes, so this is mostly cheap. */
const AGAIN_MS = 5 * 60_000;

/** `orgs` is null until the opted-in list is known. A running scan is reported by the scan itself. */
export function remoteState(useGh: boolean, scanning: boolean, local: Project[], orgs: string[] | null, asked: Asked | null): RemoteState | undefined {
  if (!useGh) return undefined;
  if (orgs === null) return "reading";
  if (!orgs.length || scanning || !local.length) return undefined;
  if (asked?.of !== askedOf(local) || asked.orgs !== orgs) return "reading";
  return asked.failed ? "failed" : undefined;
}

const NONE: Remote["projects"] = [];
const NO_ORGS: string[] = [];

/** Slots plus the remote projects, so the org view and the links see both. */
export function withRemote(slots: Record<string, Slot>, remote: Project[]): Record<string, Slot> {
  if (!remote.length) return slots;
  return { ...slots, ...Object.fromEntries(remote.map((p) => [p.path, { data: p, loading: false } as Slot])) };
}

/**
 * Repositories that are not checked out. Nothing is asked until an org is opted in and "GitHub PRs" is on, and not while a
 * scan is running. Results are cached by the app, so re-reading after a scan is cheap.
 */
export function useRemote(slots: Record<string, Slot>, useGh: boolean, scanning: boolean, /** GitHub said to wait. */ waits: boolean, paused: boolean, /** Raised by each Scan of the owner. */ clicks: number): Remote {
  const [known, setOrgs] = useState<string[] | null>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  const orgs = known ?? NO_ORGS;
  const [projects, setProjects] = useState<Project[]>(NONE);
  const [counts, setCounts] = useState({ unreadable: 0, skipped: 0 });
  const local = useMemo(() => Object.values(slots).flatMap((s) => (s.data && !s.data.remoteOnly ? [s.data] : [])), [slots]);
  const enabled = useGh && orgs.length > 0;
  const of = useMemo(() => askedOf(local), [local]);
  const latest = useRef(local);
  latest.current = local;
  const [round, setRound] = useState(0);
  const held = waits || paused;
  // what was answered last, at first the orgs as they were saved: in a pause only what the owner changed since is asked
  const last = useRef({ clicks: 0, orgs: NO_ORGS });
  useEffect(() => {
    const start = (orgs: string[]) => { last.current = { clicks: 0, orgs }; setOrgs(orgs); };
    api.remoteOrgs().then(start, () => start([]));
  }, []);
  const pause = useRef(paused);
  pause.current = paused;
  const [skipped, setSkipped] = useState(false);
  useEffect(() => {
    if (!enabled || held) return;
    const t = setInterval(() => setRound((n) => n + 1), AGAIN_MS);
    return () => clearInterval(t);
  }, [enabled, held]);
  useEffect(() => {
    let live = true;
    const local = latest.current;
    if (!enabled || scanning || !local.length) { setProjects(NONE); setCounts({ unreadable: 0, skipped: 0 }); setAsked(null); return; }
    const mine = byOwner(last.current, clicks, orgs);
    setSkipped(pause.current && !mine);
    if (pause.current && !mine) return;
    const answered = () => { last.current = { clicks, orgs }; };
    api.remoteProjects(local, true).then(
      (r) => { if (live) { answered(); setProjects(r.projects); setCounts({ unreadable: r.unreadable.length, skipped: r.skipped.length }); setAsked({ of, orgs, failed: false }); } },
      () => { if (live) { answered(); setProjects(NONE); setCounts({ unreadable: 0, skipped: 0 }); setAsked({ of, orgs, failed: true }); } },
    );
    return () => { live = false; };
  }, [enabled, scanning, of, orgs, round, clicks]);
  // what the pause held back is asked when it ends
  useEffect(() => { if (!paused && skipped) setRound((n) => n + 1); }, [paused, skipped]);
  const setOrg = useCallback((org: string, on: boolean) => { api.setRemoteOrg(org, on).then(setOrgs, () => {}); }, []);
  return { orgs, setOrg, projects, ...counts, state: paused && skipped ? undefined : remoteState(useGh, scanning, local, known, asked) };
}
