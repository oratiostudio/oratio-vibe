import { useEffect, useMemo } from "react";
import { Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import { notRead, type Note } from "../lib/watch";
import { Ring } from "./ui";
import { NeedsYou } from "./NeedsYou";
import { Briefing } from "./Briefing";
import { RunningNow, type FlightRow } from "./HomePanels";
import { pickKey, pickOf, scopeOf, type Pick } from "../lib/homeFilter";
import { tally } from "../lib/org";
import { homeNeeds, needCount } from "../lib/needs";
import { atWork, workNotes, type Work } from "../lib/work";
import { isDesktop } from "../lib/api";
import { useNow } from "../lib/useNow";
import type { RemoteState } from "../lib/useRemote";
import type { useProgrammes } from "../lib/useProgrammes";

const BOT = /dependabot|renovate/i; // routine bump PRs are not "work in flight"

export function Home({ slots, work = null, needSlots = slots, useGh = true, paused = false, notes = {}, remoteMissed = 0, remoteState, scanning, programmes: prog, hidePrivate = false, pick = null, onPick, onOpen }: { /** The group or repository Home is filtered to; kept by the caller so it outlives a visit to a project page. */ pick?: Pick | null; onPick: (pick: Pick | null) => void; hidePrivate?: boolean; /** Sessions and runner jobs. */ work?: Work | null; slots: Record<string, Slot>; /** The slots plus repositories read but not checked out, for "Needs you". */ needSlots?: Record<string, Slot>; useGh?: boolean; paused?: boolean; notes?: Record<string, Note>; remoteMissed?: number; remoteState?: RemoteState; scanning: boolean; programmes: ReturnType<typeof useProgrammes>; onOpen: (path: string, itemId?: string) => void }) {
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
  const outside = scope ? elsewhere : Object.values(needSlots).filter((s) => s.data?.remoteOnly).length + remoteMissed;
  const only = useMemo(() => (scope ? { ...scope, missing } : undefined), [scope, missing]);
  const names = all.map(([path, s]) => [path, s.data?.name ?? path.split("/").pop()!]).sort((a, b) => a[1].localeCompare(b[1]));

  const totals = useMemo(() => {
    return { ...tally(here), projects: here.length, agentic: here.filter((p) => p.agentic).length };
  }, [here]);

  const flight = useMemo(() => {
    // sessions and jobs are never cut: they are what goes on right now
    const live = atWork(work, here, !scope);
    const rows: FlightRow[] = [];
    for (const p of here) {
      for (const pr of p.prs.filter((x) => x.isDraft && !BOT.test(x.author) && !BOT.test(x.branch)).slice(0, 3)) rows.push({ p, text: `PR #${pr.number} ${pr.title}`, kind: "pr" });
      for (const it of p.items.filter((i) => i.state === "partial").slice(0, 3)) rows.push({ p, text: it.text, id: it.id, kind: "item" });
    }
    return [...live, ...rows.slice(0, Math.max(0, 8 - live.length))];
  }, [here, work, scope]);
  const now = useNow();

  const pending = unloaded.length;
  // sessions outside the folder are in the count beside Home, so they are shown also when it holds no project
  const any = all.length > 0 || scanning || needCount(homeNeeds([], work)) > 0;

  return (
    <div className="home">
      {all.length > 0 && (
        <div className="toolbar">
          <label className="sort">Show: <Select value={scope ? pickKey(pick) : "all"} onChange={(e) => onPick(pickOf(e.target.value))}>
            <Select.Option value="all">Everything</Select.Option>
            {prog.list.length > 0 && <Select.OptGroup label="Project groups">{prog.list.map((g) => <Select.Option key={g.name} value={pickKey({ kind: "group", name: g.name })}>{g.name}</Select.Option>)}</Select.OptGroup>}
            <Select.OptGroup label="Projects">{names.map(([path, name]) => <Select.Option key={path} value={pickKey({ kind: "repo", path })}>{name}</Select.Option>)}</Select.OptGroup>
          </Select></label>
        </div>
      )}

      <section className="strip" aria-label="Snapshot">
        <Stat n={totals.projects} label={totals.projects === 1 ? "project" : "projects"} />
        <Stat n={totals.agentic} label="with AI agents" />
        <Stat n={totals.partial} label="in progress" tone="now" />
        <Stat n={totals.blocked} label="blocked" tone="blocked" />
        <Stat n={totals.prs} label="open PRs" />
        <div className="stat big"><Ring percent={totals.percent ?? 0} size={72} empty={totals.percent === null} /><span>overall</span></div>
      </section>

      {all.length === 0 && !scanning && <div className="empty">No folders with <code>.git</code> or <code>.github</code> found in this folder.</div>}

      {any && (
        <Briefing projects={here} all={loaded} notes={notes} work={work} useGh={useGh} hidePrivate={hidePrivate} scanning={scanning} unread={pending + missing} outside={outside} within={scope?.name} onOpen={onOpen}>
          <NeedsYou
            projects={needProjects} work={work} only={only} scanning={scanning} remoteMissed={remoteMissed} remoteState={remoteState}
            reading={unloaded.filter(([, s]) => s.loading).length} failed={unloaded.filter(([, s]) => s.error).length}
            held={unloaded.filter(([, s]) => notRead(s)).length} stale={here.filter((p) => notes[p.path]?.error).length}
            useGh={useGh} paused={paused} hidePrivate={hidePrivate} onOpen={onOpen}
          />
        </Briefing>
      )}
      {any && <RunningNow rows={flight} notes={workNotes(work, isDesktop, !scope, now)} within={scope?.name} scanning={scanning} unread={pending + missing + elsewhere} hidePrivate={hidePrivate} onOpen={onOpen} />}
    </div>
  );
}

function Stat({ n, label, tone }: { n: number; label: string; tone?: string }) {
  return <div className={`stat ${tone ?? ""}`}><b>{n}</b><span>{label}</span></div>;
}
