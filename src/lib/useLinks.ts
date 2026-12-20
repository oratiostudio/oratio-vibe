import { useEffect, useMemo, useState } from "react";
import { api } from "./api";
import type { LinkReport, Project } from "./types";
import type { Slot } from "./useProjects";

const EMPTY: LinkReport = { links: [], warnings: [] };

/** Links and link-rule warnings joined across every project read so far. Computed on this machine; nothing is stored. */
export function useLinks(slots: Record<string, Slot>): LinkReport {
  const projects = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const [report, setReport] = useState<LinkReport>(EMPTY);
  useEffect(() => {
    let live = true;
    if (!projects.length) { setReport(EMPTY); return; }
    api.orgLinks(projects).then((r) => live && setReport(r), () => live && setReport(EMPTY));
    return () => { live = false; };
  }, [projects]);
  return report;
}

/** Warnings for one project, for its card and its page. */
export const warningsFor = (r: LinkReport, p: Project) => r.warnings.filter((w) => w.project === p.path);
