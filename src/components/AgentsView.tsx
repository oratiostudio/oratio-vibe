import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { Button, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project, RepoActivity } from "../lib/types";
import { api } from "../lib/api";
import { groupByOrg, isPrivate, visibilityOf } from "../lib/org";
import { githubProblem, inTurn, LIFETIME_MS, MOVING_MS, pages, pageStamp, committedStamp, type Entry, type LoadOptions } from "../lib/cache";
import { useOnReturn } from "../lib/useCached";
import { Freshness } from "./Freshness";
import { AgentTables } from "./AgentTables";
import { ToolCompare } from "./ToolCompare";

/** One line for all the repositories shown: the oldest answer, and the worst of what went wrong. */
function together(entries: (Entry<unknown> | undefined)[]): Entry<unknown> {
  const read = entries.flatMap((e) => (e?.value !== undefined && e.at !== undefined ? [e] : []));
  const bad = read.find((e) => e.problem === "failed") ?? read.find((e) => e.problem);
  return {
    value: read.length ? read : undefined,
    at: read.length ? Math.min(...read.map((e) => e.at!)) : undefined,
    problem: bad?.problem,
    incomplete: bad?.incomplete,
    busy: entries.some((e) => e?.busy),
    asked: entries.some((e) => e?.busy && e.asked),
  };
}

/** Which agent works where. Reads one repository at a time, only while this view is open. */
export function AgentsView({ slots, useGh, hidePrivate }: { slots: Record<string, Slot>; useGh: boolean; hidePrivate: boolean }) {
  const orgs = useMemo(() => groupByOrg(Object.values(slots).flatMap((s) => (s.data ? [s.data] : []))), [slots]);
  const [name, setName] = useState<string | null>(null);
  const current = orgs.find(([o]) => o === name) ?? orgs[0];
  const projects: Project[] = current?.[1] ?? [];

  useSyncExternalStore(pages.subscribe, pages.version, pages.version);
  const keyOf = (path: string) => `agents:${useGh}:${path}`;
  const options = (p: Project): LoadOptions<RepoActivity> => ({
    scope: p.path,
    stamp: pageStamp(p),
    local: committedStamp(p),
    lifetime: p.prs.length ? MOVING_MS : LIFETIME_MS,
    read: (ask) => api.agentActivity(p, useGh, ask).then((value) => ({ value, readAt: value.readAt, problem: githubProblem(value.github) })),
  });
  // raised to look again, as when the window comes back
  const [look, setLook] = useState(0);
  useOnReturn(() => setLook((n) => n + 1));
  const stamps = projects.map((p) => `${p.path} ${pageStamp(p)} ${pages.epochOf(p.path)}`).join("\n");
  useEffect(() => {
    let live = true;
    // one repository at a time; a switch of org or a new scan stops after the read that is running
    void inTurn(projects, () => live, async (p) => {
      const o = options(p);
      // a read already running is waited for too, so a scan arriving does not start several at once
      if (pages.due(keyOf(p.path), o.scope, o.stamp, o.lifetime) || pages.get(keyOf(p.path))?.busy) await pages.load(keyOf(p.path), o);
    });
    return () => { live = false; };
  }, [stamps, useGh, look]); // eslint-disable-line react-hooks/exhaustive-deps
  // Read again stops on leaving, on another organization and on the GitHub switch
  const stop = useRef(() => {});
  useEffect(() => () => stop.current(), [useGh, current?.[0]]);
  const readAgain = () => {
    stop.current();
    let live = true;
    stop.current = () => { live = false; };
    void inTurn(projects, () => live, (p) => pages.load(keyOf(p.path), { ...options(p), force: true }));
  };

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const entries = projects.map((p) => pages.get<RepoActivity>(keyOf(p.path)));
  const repos = projects.map((p, i) => ({ path: p.path, project: p.name, private: isPrivate(p), visibility: visibilityOf(p), activity: entries[i]?.value, error: entries[i]?.value ? undefined : entries[i]?.error }));

  return (
    <div className="orgview">
      <div className="pagehead">
        <h2 className="h2">Agents in {current[0]}</h2>
        <div className="pagetools">
          <Freshness entry={together(entries)} />
          {orgs.length > 1 && (
            <label className="sort">Organization <Select value={current[0]} onChange={(e) => setName(e.target.value)}>
              {orgs.map(([o, ps]) => <Select.Option key={o} value={o}>{o} ({ps.length})</Select.Option>)}
            </Select></label>
          )}
          <Button onClick={readAgain}>Read again</Button>
        </div>
      </div>
      <p className="muted small">Read from pull request, commit and branch metadata. Anyone can type a commit note or a branch name, so this is for reporting only.</p>
      <ToolCompare projects={projects} hidePrivate={hidePrivate} />
      <AgentTables repos={repos} hidePrivate={hidePrivate} />
    </div>
  );
}
