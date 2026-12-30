import { HomeChat, type Talk } from "./Chat";
import { useEffect, useMemo, type ReactNode } from "react";
import { Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import { notRead, type Note } from "../lib/watch";
import { NeedsHeading, NeedsYou } from "./NeedsYou";
import { useMoved, WhatIsStuck, WhatMoved } from "./Briefing";
import { ProgramLead } from "./ProgramLead";
import { RunningNow, type FlightRow } from "./HomePanels";
import { pickKey, pickOf, scopeOf, type Pick } from "../lib/homeFilter";
import { movedGap, stuck } from "../lib/briefing";
import { draftPulls, isAway } from "../lib/cloud";
import { leadFacts, startWith } from "../lib/homeLead";
import { titleOf } from "../lib/format";
import { homeNeeds, narrowed, needCount } from "../lib/needs";
import { atWork, workNotes, type Work } from "../lib/work";
import { isDesktop } from "../lib/api";
import { useNow } from "../lib/useNow";
import { isPrivate } from "../lib/org";
import { Unanswered, useQuestions } from "./Unanswered";
import type { RemoteState } from "../lib/useRemote";
import type { useProgrammes } from "../lib/useProgrammes";

export function Home({ slots, work = null, needSlots = slots, useGh = true, paused = false, notes = {}, remoteMissed = 0, remoteState, scanning, programmes: prog, hidePrivate = false, pick = null, drafts, onPick, onOpen, onAnswered = () => {}, chat, chatDocked, onChatOff }: { /** The conversation of the chat, kept by the caller. */ chat?: Talk; /** The chat is in the panel beside the page, not at the top. */ chatDocked?: boolean; onChatOff?: (path: string) => void; /** Answers were saved for this project: read it again. */ onAnswered?: (path: string) => void; /** What AI tools drafted, when something waits. */ drafts?: ReactNode; /** The group or repository Home is filtered to; kept by the caller so it outlives a visit to a project page. */ pick?: Pick | null; onPick: (pick: Pick | null) => void; hidePrivate?: boolean; /** Sessions and runner jobs. */ work?: Work | null; slots: Record<string, Slot>; /** The slots plus repositories read but not checked out, for "Needs you". */ needSlots?: Record<string, Slot>; useGh?: boolean; paused?: boolean; notes?: Record<string, Note>; remoteMissed?: number; remoteState?: RemoteState; scanning: boolean; programmes: ReturnType<typeof useProgrammes>; onOpen: (path: string, itemId?: string) => void }) {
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

  const flight = useMemo(() => {
    const rows: FlightRow[] = atWork(work, here, !scope);
    for (const p of here) {
      for (const pr of draftPulls(p)) rows.push({ p, text: `PR #${pr.number} ${pr.title}`, kind: "pr", away: isAway(p, pr) });
      for (const it of p.items.filter((i) => i.state === "partial")) rows.push({ p, text: titleOf(it), id: it.id, kind: "item" });
    }
    return rows;
  }, [here, work, scope]);
  const now = useNow();
  const questions = useQuestions(hidePrivate, onAnswered);
  const unfinished = here.filter((p) => p.unanswered).sort((a, b) => a.name.localeCompare(b.name));

  const pending = unloaded.length;
  // sessions outside the folder are in the count beside Home, so they are shown also when it holds no project
  const any = all.length > 0 || scanning || needCount(homeNeeds([], work)) > 0;

  // Rows are worked out across every project, then narrowed, so what an item blocks elsewhere is still counted.
  const whole = useMemo(() => homeNeeds(needProjects, work), [needProjects, work]);
  const needs = useMemo(() => (scope ? narrowed(whole, (r) => scope.paths.has(r.path)) : whole), [whole, scope]);
  const m = useMoved(here, notes, now);
  const still = stuck(here, notes, work, !scope, now, m.landed);
  const facts = leadFacts({ projects: here, needs, moved: m.moved, movedRead: m.moved.length === m.asked && m.moved.every((x) => !movedGap(x, now, true)), days: m.days, landed: m.landed, now });
  const read = {
    projects: needProjects, work, only, scanning, remoteMissed, remoteState, useGh, paused,
    reading: unloaded.filter(([, x]) => x.loading).length, failed: unloaded.filter(([, x]) => x.error).length,
    held: unloaded.filter(([, x]) => notRead(x)).length, stale: here.filter((p) => notes[p.path]?.error).length,
  };
  const shared = { projects: here, notes, work, useGh, hidePrivate, scanning, unread: pending + missing, outside, within: scope?.name, onOpen };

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

      {all.length === 0 && !scanning && <div className="empty">No folders with <code>.git</code> or <code>.github</code> found in this folder.</div>}

      {!any && drafts}
      {any && (
        <>
          {isDesktop && chat && <HomeChat projects={here} hidden={hidePrivate} talk={chat} dock={chatDocked} onOff={onChatOff} />}
          <NeedsHeading needs={needs} {...read} />
          {drafts}
          <ProgramLead {...shared} all={loaded} days={m.days} landed={m.landed} facts={facts} start={startWith(needs, still, hidePrivate)} />
          <div className="dash">
            <div className="dash-col">
              <NeedsYou needs={needs} {...read} hidePrivate={hidePrivate} onOpen={onOpen} />
              {unfinished.length > 0 && (
                <section className="panel" aria-label="Unfinished questions">
                  <div className="ph"><h2>Unfinished questions</h2></div>
                  <ul className="hrows">
                    {unfinished.map((p) => (
                      <li key={p.path} className="hrow">
                        <div className="hbody"><button type="button" className="linkbtn" onClick={() => onOpen(p.path)}>{p.name}</button></div>
                        <Unanswered p={p} masked={hidePrivate && isPrivate(p)} failed={questions.failed} onAsk={questions.ask} />
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              <WhatMoved {...shared} days={m.days} onDays={m.setDays} moved={m.moved} asked={m.asked} error={m.error} now={now} />
            </div>
            <div className="dash-col">
              <WhatIsStuck {...shared} landed={m.landed} now={now} />
              <RunningNow rows={flight} notes={workNotes(work, isDesktop, !scope, now)} within={scope?.name} scanning={scanning} unread={pending + missing + elsewhere} hidePrivate={hidePrivate} onOpen={onOpen} />
            </div>
          </div>
        </>
      )}
      {questions.dialog}
    </div>
  );
}
