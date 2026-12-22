import { useMemo, useState } from "react";
import { Select, SegmentedControl } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Project } from "../lib/types";
import { activityScore, ago, needsAttention } from "../lib/format";
import { AgentBadge, Bar, Pill, Ring } from "./ui";
import { Programmes } from "./Programmes";
import { NeedsYou } from "./NeedsYou";
import { isPrivate, shown as maskText } from "../lib/org";
import { warningsFor } from "../lib/useLinks";
import type { LinkReport } from "../lib/types";
import type { useProgrammes } from "../lib/useProgrammes";

const BOT = /dependabot|renovate/i; // routine bump PRs are not "work in flight"
type Filter = "all" | "agentic" | "attention" | "roadmap";
const FILTERS: [Filter, string][] = [["all", "All"], ["agentic", "🤖 Uses AI"], ["attention", "Needs a look"], ["roadmap", "Has a roadmap"]];

export function Home({ slots, needSlots = slots, useGh = true, remoteMissed = 0, scanning, programmes: prog, hidePrivate = false, links, onOpen }: { hidePrivate?: boolean; links?: LinkReport; slots: Record<string, Slot>; /** The slots plus repositories read but not checked out, for "Needs you". */ needSlots?: Record<string, Slot>; useGh?: boolean; remoteMissed?: number; scanning: boolean; programmes: ReturnType<typeof useProgrammes>; onOpen: (path: string, itemId?: string) => void }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [sort, setSort] = useState<"active" | "name" | "progress">("active");
  const all = Object.entries(slots);
  const loaded = all.flatMap(([, s]) => (s.data ? [s.data] : []));
  const needProjects = useMemo(() => Object.values(needSlots).flatMap((s) => (s.data ? [s.data] : [])), [needSlots]);

  const totals = useMemo(() => {
    const t = { projects: loaded.length, agentic: loaded.filter((p) => p.agentic).length, now: 0, blocked: 0, next: 0, done: 0, prs: 0 };
    for (const p of loaded) { t.now += p.counts.partial; t.blocked += p.counts.blocked; t.next += p.counts.todo; t.done += p.counts.done; t.prs += p.prs.length; }
    const total = t.now + t.blocked + t.next + t.done;
    return { ...t, percent: total ? Math.round(((t.done + t.now * 0.5) / total) * 100) : 0 };
  }, [loaded]);

  const flight = useMemo(() => {
    const rows: { p: Project; text: string; id?: string; kind: "item" | "pr" }[] = [];
    for (const p of loaded) {
      for (const pr of p.prs.filter((x) => x.isDraft && !BOT.test(x.author) && !BOT.test(x.branch)).slice(0, 3)) rows.push({ p, text: `PR #${pr.number} ${pr.title}`, kind: "pr" });
      for (const it of p.items.filter((i) => i.state === "partial").slice(0, 3)) rows.push({ p, text: it.text, id: it.id, kind: "item" });
    }
    return rows.slice(0, 8);
  }, [loaded]);

  const shown = useMemo(() => {
    const keep = (p: Project) => filter === "all" || (filter === "agentic" && p.agentic) || (filter === "attention" && needsAttention(p)) || (filter === "roadmap" && p.items.length > 0);
    const cmp: Record<typeof sort, (a: Project, b: Project) => number> = {
      active: (a, b) => activityScore(b) - activityScore(a) || a.name.localeCompare(b.name),
      name: (a, b) => a.name.localeCompare(b.name),
      progress: (a, b) => b.percent - a.percent,
    };
    return loaded.filter(keep).sort(cmp[sort]);
  }, [loaded, filter, sort]);

  const pending = all.filter(([, s]) => !s.data).length;

  return (
    <div className="home">
      {(all.length > 0 || scanning) && (
        <NeedsYou
          projects={needProjects} scanning={scanning} remoteMissed={remoteMissed}
          reading={scanning ? all.filter(([, s]) => !s.data && !s.error).length : 0} failed={all.filter(([, s]) => s.error).length}
          useGh={useGh} hidePrivate={hidePrivate} onOpen={onOpen}
        />
      )}

      <section className="strip" aria-label="Snapshot">
        <Stat n={totals.projects} label="projects" />
        <Stat n={totals.agentic} label="with AI agents" />
        <Stat n={totals.now} label="in progress" tone="now" />
        <Stat n={totals.blocked} label="blocked" tone="blocked" />
        <Stat n={totals.prs} label="open PRs" />
        <div className="stat big"><Ring percent={totals.percent} size={72} empty={totals.next + totals.done + totals.now + totals.blocked === 0} /><span>overall</span></div>
      </section>

      {flight.length > 0 && (
        <section aria-label="Being worked on now">
          <h2 className="h2">▶ Being worked on now</h2>
          <ul className="flight">
            {flight.map((r, i) => (
              <li key={i}>
                <button onClick={() => onOpen(r.p.path, r.id)}>
                  <span className="proj">{r.p.name}</span>
                  <span className="txt">{r.kind === "pr" ? "⑂ " : ""}{maskText({ text: r.text, private: isPrivate(r.p), rowId: null }, hidePrivate)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {all.length > 0 && <Programmes slots={slots} list={prog.list} error={prog.error} onSave={prog.save} onOpen={(path) => onOpen(path)} />}

      <div className="toolbar">
        <SegmentedControl aria-label="Filter projects" onChange={(i) => setFilter(FILTERS[i][0])}>
          {FILTERS.map(([k, l]) => <SegmentedControl.Button key={k} selected={filter === k}>{l}</SegmentedControl.Button>)}
        </SegmentedControl>
        <label className="sort">Sort <Select size="small" value={sort} onChange={(e) => setSort(e.target.value as typeof sort)}>
          <Select.Option value="active">Most active</Select.Option><Select.Option value="progress">Most done</Select.Option><Select.Option value="name">Name</Select.Option>
        </Select></label>
      </div>

      {pending > 0 && <p className="muted">{scanning ? `Reading ${pending} more…` : `${pending} could not be read`}</p>}
      {all.length === 0 && !scanning && <div className="empty">No folders with <code>.git</code> or <code>.github</code> found in this folder.</div>}

      <div className="grid">
        {shown.map((p) => <Card key={p.path} p={p} warnings={links ? warningsFor(links, p).map((w) => w.message) : []} onOpen={() => onOpen(p.path)} />)}
        {all.filter(([, s]) => !s.data).map(([path, s]) => (
          <div key={path} className={`card skeleton${s.error ? " err" : ""}`}>{s.error ? <>Could not read<br /><span className="muted">{path.split("/").pop()}: {s.error}</span></> : <span className="muted">{path.split("/").pop()}…</span>}</div>
        ))}
      </div>
    </div>
  );
}

function Stat({ n, label, tone }: { n: number; label: string; tone?: string }) {
  return <div className={`stat ${tone ?? ""}`}><b>{n}</b><span>{label}</span></div>;
}

function Card({ p, warnings, onOpen }: { p: Project; warnings: string[]; onOpen: () => void }) {
  const none = p.items.length === 0;
  return (
    <button className="card" onClick={onOpen} aria-label={`Open ${p.name}`}>
      <div className="card-top">
        <Ring percent={p.percent} size={64} empty={none} />
        <div className="card-title">
          <h3>{p.name}</h3>
          <AgentBadge agentic={p.agentic} signals={p.signals} />
        </div>
      </div>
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
        {p.dirty > 0 && <span className="warn" title="Uncommitted changes">● {p.dirty} changed</span>}
        {p.prs.length > 0 && <span>{p.prs.length} PR{p.prs.length > 1 ? "s" : ""}</span>}
        <span className="spacer" />
        <span className="muted">{ago(p.lastCommitTs)}</span>
      </div>
    </button>
  );
}
