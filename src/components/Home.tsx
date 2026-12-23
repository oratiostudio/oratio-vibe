import { useEffect, useMemo, useState } from "react";
import { Label, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project } from "../lib/types";
import { activityScore, ago, hasRoadmap, looseEnds, needsAttention } from "../lib/format";
import { AgentBadge, Bar, PickButton, Pill, Ring } from "./ui";
import { Programmes } from "./Programmes";
import { NeedsYou } from "./NeedsYou";
import { RunningNow, type FlightRow } from "./HomePanels";
import { FILTERS, focusFilter, focusPicked, scopeOf, togglePick, type Filter, type Pick } from "../lib/homeFilter";
import { warningsFor } from "../lib/useLinks";
import type { RemoteState } from "../lib/useRemote";
import type { LinkReport } from "../lib/types";
import type { useProgrammes } from "../lib/useProgrammes";

const BOT = /dependabot|renovate/i; // routine bump PRs are not "work in flight"

export function Home({ slots, needSlots = slots, useGh = true, remoteMissed = 0, remoteState, scanning, programmes: prog, hidePrivate = false, links, pick = null, initialFilter = "all", onPick, onOpen }: { /** The group or repository Home is filtered to; kept by the caller so it outlives a visit to a project page. */ pick?: Pick | null; initialFilter?: Filter; onPick: (pick: Pick | null) => void; hidePrivate?: boolean; links?: LinkReport; slots: Record<string, Slot>; /** The slots plus repositories read but not checked out, for "Needs you". */ needSlots?: Record<string, Slot>; useGh?: boolean; remoteMissed?: number; remoteState?: RemoteState; scanning: boolean; programmes: ReturnType<typeof useProgrammes>; onOpen: (path: string, itemId?: string) => void }) {
  const [filter, setFilter] = useState<Filter>(initialFilter);
  const [sort, setSort] = useState<"active" | "name" | "progress">("active");
  const all = Object.entries(slots);
  const loaded = all.flatMap(([, s]) => (s.data ? [s.data] : []));
  const needProjects = useMemo(() => Object.values(needSlots).flatMap((s) => (s.data ? [s.data] : [])), [needSlots]);

  const scope = useMemo(() => scopeOf(pick, prog.list, slots), [pick, prog.list, slots]);
  // the group was deleted or renamed, or the repository is no longer found: drop the filter
  useEffect(() => { if (pick && !scope) onPick(null); }, [pick, scope, onPick]);
  const inScope = (path: string) => !scope || scope.paths.has(path);
  const here = loaded.filter((p) => inScope(p.path));
  const unloaded = all.filter(([path, s]) => !s.data && inScope(path));
  const missing = scope ? [...scope.paths].filter((path) => !needSlots[path]).length : 0;
  // Running now lists checkouts only, so a selected repository that is not checked out counts as unread there.
  const elsewhere = scope ? [...scope.paths].filter((path) => needSlots[path]?.data?.remoteOnly).length : 0;
  const only = useMemo(() => (scope ? { ...scope, missing } : undefined), [scope, missing]);
  const pickedGroup = scope && pick?.kind === "group" ? pick.name : null;
  const pickedRepo = scope && pick?.kind === "repo" ? pick.path : null;

  const totals = useMemo(() => {
    const t = { projects: here.length, agentic: here.filter((p) => p.agentic).length, now: 0, blocked: 0, next: 0, done: 0, prs: 0 };
    for (const p of here) { t.now += p.counts.partial; t.blocked += p.counts.blocked; t.next += p.counts.todo; t.done += p.counts.done; t.prs += p.prs.length; }
    const total = t.now + t.blocked + t.next + t.done;
    return { ...t, percent: total ? Math.round(((t.done + t.now * 0.5) / total) * 100) : 0 };
  }, [here]);

  const flight = useMemo(() => {
    const rows: FlightRow[] = [];
    for (const p of here) {
      for (const pr of p.prs.filter((x) => x.isDraft && !BOT.test(x.author) && !BOT.test(x.branch)).slice(0, 3)) rows.push({ p, text: `PR #${pr.number} ${pr.title}`, kind: "pr" });
      for (const it of p.items.filter((i) => i.state === "partial").slice(0, 3)) rows.push({ p, text: it.text, id: it.id, kind: "item" });
    }
    return rows.slice(0, 8);
  }, [here]);

  const shown = useMemo(() => {
    const keep = (p: Project) => filter === "all" || (filter === "agentic" && p.agentic) || (filter === "attention" && needsAttention(p)) || (filter === "roadmap" && hasRoadmap(p));
    const cmp: Record<typeof sort, (a: Project, b: Project) => number> = {
      active: (a, b) => activityScore(b) - activityScore(a) || a.name.localeCompare(b.name),
      name: (a, b) => a.name.localeCompare(b.name),
      progress: (a, b) => b.percent - a.percent,
    };
    return here.filter(keep).sort(cmp[sort]);
  }, [here, filter, sort]);

  const pending = unloaded.length;
  const [, filterName, filterAbout] = FILTERS.find(([k]) => k === filter)!;
  const noMatch = filter !== "all" && shown.length === 0 && here.length > 0 && !scanning;
  const clearFilter = <button type="button" className="linkbtn" onClick={(e) => { focusFilter(e.currentTarget.closest(".home")); setFilter("all"); }}>Clear filter</button>;

  return (
    <div className="home">
      {scope && (
        <div className="showing" role="status">
          <span>Showing <b>{scope.name}</b></span> <span aria-hidden="true">·</span> <button type="button" className="linkbtn" onClick={(e) => { focusPicked(e.currentTarget.closest(".home")); onPick(null); }}>Show all</button>
        </div>
      )}

      <section className="strip" aria-label="Snapshot">
        <Stat n={totals.projects} label={totals.projects === 1 ? "project" : "projects"} />
        <Stat n={totals.agentic} label="with AI agents" />
        <Stat n={totals.now} label="in progress" tone="now" />
        <Stat n={totals.blocked} label="blocked" tone="blocked" />
        <Stat n={totals.prs} label="open PRs" />
        <div className="stat big"><Ring percent={totals.percent} size={72} empty={totals.next + totals.done + totals.now + totals.blocked === 0} /><span>overall</span></div>
      </section>

      {all.length > 0 && <Programmes slots={slots} list={prog.list} error={prog.error} selected={pickedGroup} hidePrivate={hidePrivate} onPick={(name) => onPick(togglePick(pick, { kind: "group", name }))} onSave={prog.save} onOpen={(path) => onOpen(path)} />}

      <div className="toolbar">
        <label className="sort">Show: <Select id="home-show" size="small" value={filter} aria-describedby={filter === "all" ? undefined : "home-show-about"} onChange={(e) => setFilter(e.target.value as Filter)}>
          {FILTERS.map(([k, l, d]) => <Select.Option key={k} value={k} title={d}>{l}</Select.Option>)}
        </Select></label>
        <label className="sort">Sort <Select size="small" value={sort} onChange={(e) => setSort(e.target.value as typeof sort)}>
          <Select.Option value="active">Most active</Select.Option><Select.Option value="progress">Most done</Select.Option><Select.Option value="name">Name</Select.Option>
        </Select></label>
      </div>

      {filter !== "all" && <p className="muted small about" role="status"><span id="home-show-about">{filterAbout}</span> {!noMatch && clearFilter}</p>}

      {pending > 0 && <p className="muted">{scanning ? `Reading ${pending} more…` : `${pending} could not be read`}</p>}
      {all.length === 0 && !scanning && <div className="empty">No folders with <code>.git</code> or <code>.github</code> found in this folder.</div>}
      {noMatch && (
        <div className="empty" role="status">No {scope ? `repository in ${scope.name}` : "project"}{pending > 0 ? " that was read" : ""} matches “{filterName}”. {clearFilter}</div>
      )}
      {scope && here.length === 0 && pending === 0 && !scanning && <p className="muted">No checked-out repository of {scope.name} is in this scan.</p>}

      <div className="grid">
        {shown.map((p) => <Card key={p.path} p={p} warnings={links ? warningsFor(links, p).map((w) => w.message) : []} selected={pickedRepo === p.path} onPick={() => onPick(togglePick(pick, { kind: "repo", path: p.path }))} onOpen={() => onOpen(p.path)} />)}
        {unloaded.map(([path, s]) => (
          <div key={path} className={`card skeleton${s.error ? " err" : ""}`}>{s.error ? <>Could not read<br /><span className="muted">{path.split("/").pop()}: {s.error}</span></> : <span className="muted">{path.split("/").pop()}…</span>}</div>
        ))}
      </div>

      {(all.length > 0 || scanning) && (
        <NeedsYou
          projects={needProjects} only={only} scanning={scanning} remoteMissed={remoteMissed} remoteState={remoteState}
          reading={scanning ? unloaded.filter(([, s]) => !s.error).length : 0} failed={unloaded.filter(([, s]) => s.error).length}
          useGh={useGh} hidePrivate={hidePrivate} onOpen={onOpen}
        />
      )}

      {(all.length > 0 || scanning) && <RunningNow rows={flight} within={scope?.name} scanning={scanning} unread={pending + missing + elsewhere} hidePrivate={hidePrivate} onOpen={onOpen} />}
    </div>
  );
}

function Stat({ n, label, tone }: { n: number; label: string; tone?: string }) {
  return <div className={`stat ${tone ?? ""}`}><b>{n}</b><span>{label}</span></div>;
}

/** A repository card. Clicking it filters Home to the repository; "Open" goes to its page. */
export function Card({ p, warnings, selected, onPick, onOpen }: { p: Project; warnings: string[]; selected: boolean; onPick: () => void; onOpen: () => void }) {
  const none = !hasRoadmap(p);
  const ends = looseEnds(p);
  // the count row below already says how many are blocked, so that is repeated here only when it is the sole reason
  const loose = ends.length > 1 ? ends.filter((r) => !r.endsWith(" blocked")) : ends;
  return (
    <div className={`card pickable${selected ? " on" : ""}`}>
      <div className="card-top">
        <Ring percent={p.percent} size={64} empty={none} />
        <div className="card-title">
          <h3><PickButton name={p.name} selected={selected} onPick={onPick} /></h3>
          {selected && <span className="onmark">✓ Selected</span>}
        </div>
      </div>
      {(p.agentic || !none || loose.length > 0) && (
        <ul className="statuses" aria-label={`Status of ${p.name}`}>
          {p.agentic && <li><AgentBadge agentic signals={p.signals} /></li>}
          {!none && <li><Label variant="secondary"><span aria-hidden="true">☰&nbsp;</span>Has a roadmap</Label></li>}
          {loose.length > 0 && <li className="loose"><Label variant="attention"><span aria-hidden="true">⚑&nbsp;</span>Loose ends</Label> <span className="muted small">{loose.join(", ")}</span></li>}
        </ul>
      )}
      {none ? (
        <p className="muted small">{p.noTracker ? <><b>No task list.</b> </> : null}No roadmap, backlog or in-progress file found. Add a <code>ROADMAP.md</code> or <code>TODO.md</code> with checkboxes.</p>
      ) : (
        <>
          <Bar counts={p.counts} />
          <div className="pills">
            <Pill s="partial" n={p.counts.partial} /><Pill s="todo" n={p.counts.todo} />
            <Pill s="blocked" n={p.counts.blocked} /><Pill s="done" n={p.counts.done} />
          </div>
        </>
      )}
      {p.manifest?.state === "invalid" && <p className="muted small" role="alert">⚠ <code>.agentic/project.toml</code> was not used: {p.manifest.value}</p>}
      {warnings.map((w, i) => <p key={i} className="muted small" role="alert">⚠ {w}</p>)}
      <div className="foot">
        {p.git ? <span title="Current branch">⑂ {p.branch ?? "detached"}</span> : <span title="Has .github but no .git">no git</span>}
        {p.prs.length > 0 && <span>{p.prs.length} PR{p.prs.length > 1 ? "s" : ""}</span>}
        <span className="spacer" />
        <span className="muted">{ago(p.lastCommitTs)}</span>
        <button type="button" className="act" aria-label={`Open ${p.name}`} onClick={onOpen}>Open</button>
      </div>
    </div>
  );
}
