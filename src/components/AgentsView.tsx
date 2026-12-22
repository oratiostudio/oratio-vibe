import { useEffect, useMemo, useRef, useState } from "react";
import { Button, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project, RepoActivity } from "../lib/types";
import { api } from "../lib/api";
import { groupByOrg, isPrivate } from "../lib/org";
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
  // what has been asked for, so a scan arriving does not read the same repository again
  const asked = useRef(new Set<string>());
  const queue = useRef(Promise.resolve());
  const keyOf = (path: string) => `${round}:${useGh}:${path}`;
  useEffect(() => {
    for (const p of projects) {
      const key = `${round}:${useGh}:${p.path}`;
      if (asked.current.has(key)) continue;
      asked.current.add(key);
      queue.current = queue.current.then(() =>
        api.agentActivity(p, useGh).then(
          (activity) => setReads((m) => ({ ...m, [key]: { activity } })),
          (e) => setReads((m) => ({ ...m, [key]: { error: String(e) } })),
        ),
      );
    }
  }, [projects, useGh, round]);

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const repos = projects.map((p) => ({ path: p.path, project: p.name, private: isPrivate(p), ...reads[keyOf(p.path)] }));

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">Agents in {current[0]}</h2>
        <Button size="small" onClick={() => setRound((n) => n + 1)}>Read again</Button>
        {orgs.length > 1 && (
          <label className="sort">Org <Select size="small" value={current[0]} onChange={(e) => setName(e.target.value)}>
            {orgs.map(([o, ps]) => <Select.Option key={o} value={o}>{o} ({ps.length})</Select.Option>)}
          </Select></label>
        )}
      </div>
      <p className="muted small">Read from pull request, commit and branch metadata. Anyone can type a trailer or a branch name, so this is for reporting only.</p>
      <AgentTables repos={repos} hidePrivate={hidePrivate} />
    </div>
  );
}
