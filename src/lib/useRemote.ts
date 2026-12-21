import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "./api";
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
}

const NONE: Remote["projects"] = [];

/** Slots plus the remote projects, so the org view and the links see both. */
export function withRemote(slots: Record<string, Slot>, remote: Project[]): Record<string, Slot> {
  if (!remote.length) return slots;
  return { ...slots, ...Object.fromEntries(remote.map((p) => [p.path, { data: p, loading: false } as Slot])) };
}

/**
 * Repositories that are not checked out. Nothing is asked until an org is opted in and "GitHub PRs" is on, and not while a
 * scan is running. Results are cached by the app, so re-reading after a scan is cheap.
 */
export function useRemote(slots: Record<string, Slot>, useGh: boolean, scanning: boolean): Remote {
  const [orgs, setOrgs] = useState<string[]>([]);
  const [projects, setProjects] = useState<Project[]>(NONE);
  const [counts, setCounts] = useState({ unreadable: 0, skipped: 0 });
  const local = useMemo(() => Object.values(slots).flatMap((s) => (s.data && !s.data.remoteOnly ? [s.data] : [])), [slots]);
  useEffect(() => { api.remoteOrgs().then(setOrgs, () => setOrgs([])); }, []);
  const enabled = useGh && orgs.length > 0;
  useEffect(() => {
    let live = true;
    if (!enabled || scanning || !local.length) { setProjects(NONE); setCounts({ unreadable: 0, skipped: 0 }); return; }
    api.remoteProjects(local, true).then(
      (r) => { if (live) { setProjects(r.projects); setCounts({ unreadable: r.unreadable.length, skipped: r.skipped.length }); } },
      () => { if (live) { setProjects(NONE); setCounts({ unreadable: 0, skipped: 0 }); } },
    );
    return () => { live = false; };
  }, [enabled, scanning, local, orgs]);
  const setOrg = useCallback((org: string, on: boolean) => { api.setRemoteOrg(org, on).then(setOrgs, () => {}); }, []);
  return { orgs, setOrg, projects, ...counts };
}
