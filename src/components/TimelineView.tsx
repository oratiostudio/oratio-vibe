import { useEffect, useMemo, useState } from "react";
import { Button, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project, Timeline } from "../lib/types";
import { api } from "../lib/api";
import { isPrivate, privacyLabel, visibilityOf } from "../lib/org";
import { latestReads } from "../lib/agents";
import { pinProject } from "../lib/timeline";
import { TimelineTables } from "./TimelineTables";

type Read = { timeline?: Timeline; error?: string };

/** Roadmap progress over time for one project: picked from `slots` in the sidebar's view, or `project` on its own page. Reads only while this view is open. */
export function TimelineView({ slots, project, useGh, hidePrivate }: { slots?: Record<string, Slot>; project?: Project; useGh: boolean; hidePrivate: boolean }) {
  const projects = useMemo(() => (project ? [project] : Object.values(slots ?? {}).flatMap((s) => (s.data ? [s.data] : [])).sort((a, b) => a.name.localeCompare(b.name))), [slots, project]);
  const [path, setPath] = useState<string | null>(null);
  const pinned = pinProject(path, projects.map((p) => p.path));
  if (pinned !== path) setPath(pinned);
  const current = projects.find((p) => p.path === pinned) ?? projects[0];

  const [reads, setReads] = useState<Record<string, Read>>({});
  const [round, setRound] = useState(0);
  const [want] = useState(latestReads);
  const key = `${round}:${useGh}:${current?.path}`;
  useEffect(() => {
    if (!current) return;
    want([{
      key,
      run: () => api.timeline(current, useGh).then(
        (timeline) => setReads((m) => ({ ...m, [key]: { timeline } })),
        (e) => setReads((m) => ({ ...m, [key]: { error: String(e) } })),
      ),
    }]);
  }, [current, key, useGh, want]);

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const read = reads[key];
  const priv = isPrivate(current);

  return (
    <div className="orgview tl">
      <div className="tl-head">
        <h2>Timeline</h2>
        {projects.length > 1 ? (
          <Select aria-label="Project" value={current.path} onChange={(e) => setPath(e.target.value)}>
            {projects.map((p) => <Select.Option key={p.path} value={p.path}>{p.name}</Select.Option>)}
          </Select>
        ) : !project && <strong>{current.name}</strong>}
        {priv && <span className="muted small">🔒 {privacyLabel(visibilityOf(current))}</span>}
        <Button onClick={() => setRound((n) => n + 1)}>Read again</Button>
      </div>
      <div className="tl-about muted small">
        <span>From the task list's git history on the checked-out branch.</span>
        <details>
          <summary>About these figures</summary>
          <p>Each day shows the task lists as they stood after that day's last commit (UTC). Time to merge runs from a pull request's first commit to its merge. Agents are read from metadata anyone can type, so this is for reporting only.</p>
        </details>
      </div>
      {!read && <p className="muted small">Reading…</p>}
      {read?.error && <p className="small">⚠ {priv && hidePrivate ? "Could not be read" : read.error}</p>}
      {read?.timeline && <TimelineTables key={current.path} timeline={read.timeline} isPrivate={priv} hidePrivate={hidePrivate} />}
    </div>
  );
}
