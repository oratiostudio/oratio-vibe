import { useMemo, useState } from "react";
import { Button, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project, Timeline } from "../lib/types";
import { api } from "../lib/api";
import { isPrivate, privacyLabel, visibilityOf } from "../lib/org";
import { githubProblem, LIFETIME_MS, MOVING_MS, pageStamp, committedStamp } from "../lib/cache";
import { useCached } from "../lib/useCached";
import { Freshness } from "./Freshness";
import { pinProject } from "../lib/timeline";
import { TimelineTables } from "./TimelineTables";

/** Roadmap progress over time for one project: picked from `slots` in the sidebar's view, or `project` on its own page. Reads only while this view is open. */
export function TimelineView({ slots, project, useGh, hidePrivate }: { slots?: Record<string, Slot>; project?: Project; useGh: boolean; hidePrivate: boolean }) {
  const projects = useMemo(() => (project ? [project] : Object.values(slots ?? {}).flatMap((s) => (s.data ? [s.data] : [])).sort((a, b) => a.name.localeCompare(b.name))), [slots, project]);
  const [path, setPath] = useState<string | null>(null);
  const pinned = pinProject(path, projects.map((p) => p.path));
  if (pinned !== path) setPath(pinned);
  const current = projects.find((p) => p.path === pinned) ?? projects[0];

  const { entry, refresh } = useCached<Timeline>(current ? `timeline:${useGh}:${current.path}` : null, {
    scope: current?.path ?? "",
    stamp: current ? pageStamp(current) : "",
    local: current ? committedStamp(current) : "",
    lifetime: current?.prs?.length ? MOVING_MS : LIFETIME_MS,
    read: (ask) => api.timeline(current!, useGh, ask).then((value) => ({ value, readAt: value.readAt, problem: githubProblem(value.github) })),
  });

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const priv = isPrivate(current);

  return (
    <div className="orgview tl">
      <div className={project ? "tl-head in-project" : "tl-head"}>
        <h2>Timeline</h2>
        {projects.length > 1 ? (
          <Select aria-label="Project" value={current.path} onChange={(e) => setPath(e.target.value)}>
            {projects.map((p) => <Select.Option key={p.path} value={p.path}>{p.name}</Select.Option>)}
          </Select>
        ) : !project && <strong>{current.name}</strong>}
        {priv && <span className="muted small">🔒 {privacyLabel(visibilityOf(current))}</span>}
        <Button aria-disabled={entry.busy} onClick={() => { if (!entry.busy) refresh(); }}>Read again</Button>
        <Freshness entry={entry} />
      </div>
      <div className="tl-about muted small">
        <span>From the task list's git history on the checked-out branch.</span>
        <details>
          <summary>About these figures</summary>
          <p>Each day shows the task lists as they stood after that day's last commit (UTC). Time to merge runs from a pull request's first commit to its merge. Agents are read from metadata anyone can type, so this is for reporting only.</p>
        </details>
      </div>
      {!entry.value && entry.busy && <p className="muted small">Reading…</p>}
      {entry.error && <p className="small">⚠ {priv && hidePrivate ? "Could not be read" : entry.error}</p>}
      {entry.value && <TimelineTables key={current.path} timeline={entry.value} isPrivate={priv} hidePrivate={hidePrivate} />}
    </div>
  );
}
