import { useEffect, useMemo, useState } from "react";
import { Button, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project, RepoActivity } from "../lib/types";
import { api } from "../lib/api";
import { groupByOrg, isPrivate, visibilityOf } from "../lib/org";
import { latestReads } from "../lib/agents";
import { AgentTables } from "./AgentTables";

type Read = { activity?: RepoActivity; error?: string };

/** Which agent works where. Reads one repository at a time, only while this view is open. */
export function AgentsView({ slots, useGh, hidePrivate }: { slots: Record<string, Slot>; useGh: boolean; hidePrivate: boolean }) {
  const orgs = useMemo(() => groupByOrg(Object.values(slots).flatMap((s) => (s.data ? [s.data] : []))), [slots]);
  const [name, setName] = useState<string | null>(null);
  const current = orgs.find(([o]) => o === name) ?? orgs[0];
  const projects: Project[] = current?.[1] ?? [];

  const [reads, setReads] = useState<Record<string, Read>>({});
  const [round, setRound] = useState(0);
  // a scan arriving does not read the same repository again, and a switch of org does not wait for the old reads
  const [want] = useState(latestReads);
  const keyOf = (path: string) => `${round}:${useGh}:${path}`;
  useEffect(() => {
    want(projects.map((p) => {
      const key = `${round}:${useGh}:${p.path}`;
      return {
        key,
        run: () => api.agentActivity(p, useGh).then(
          (activity) => setReads((m) => ({ ...m, [key]: { activity } })),
          (e) => setReads((m) => ({ ...m, [key]: { error: String(e) } })),
        ),
      };
    }));
  }, [projects, useGh, round, want]);

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const repos = projects.map((p) => ({ path: p.path, project: p.name, private: isPrivate(p), visibility: visibilityOf(p), ...reads[keyOf(p.path)] }));

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">Agents in {current[0]}</h2>
        <Button size="small" onClick={() => setRound((n) => n + 1)}>Read again</Button>
        {orgs.length > 1 && (
          <label className="sort">Organization <Select size="small" value={current[0]} onChange={(e) => setName(e.target.value)}>
            {orgs.map(([o, ps]) => <Select.Option key={o} value={o}>{o} ({ps.length})</Select.Option>)}
          </Select></label>
        )}
      </div>
      <p className="muted small">Read from pull request, commit and branch metadata. Anyone can type a commit note or a branch name, so this is for reporting only.</p>
      <AgentTables repos={repos} hidePrivate={hidePrivate} />
    </div>
  );
}
