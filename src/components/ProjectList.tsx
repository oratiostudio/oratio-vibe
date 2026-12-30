import { useMemo, useState } from "react";
import { Button, Label, Select } from "@primer/react";
import { PlusIcon } from "@primer/octicons-react";
import type { Slot } from "../lib/useProjects";
import type { LinkReport, Programme, Project } from "../lib/types";
import { activityScore, ago, hasRoadmap, looseEnds, needsAttention } from "../lib/format";
import { AgentBadge, Pill, Ring } from "./ui";
import { FILTERS, focusFilter, scopeOf, type Filter } from "../lib/homeFilter";
import { warningsFor } from "../lib/useLinks";
import { useNow } from "../lib/useNow";
import { notRead, type Note } from "../lib/watch";
import { watchProblem } from "./WatchNote";
import { githubTrouble } from "../lib/checks";
import { isPrivate } from "../lib/org";
import { hideAnswers, missingText } from "../lib/readiness";
import { Unanswered, useQuestions } from "./Unanswered";
import { workBadges, type Badge, type Work } from "../lib/work";

/** Every project in the scan, one card each; or one group's, when opened from Program. */
export function ProjectList({ hidePrivate, slots, notes = {}, work = null, groups, group = null, scanning, links, initialFilter = "all", onShowAll, onOpen, onNew, onDrafts, onAnswered = () => {} }: { /** Answers were saved for this project: read it again. */ onAnswered?: (path: string) => void; hidePrivate: boolean;
  slots: Record<string, Slot>; /** How each project's last looks went. */ notes?: Record<string, Note>; work?: Work | null; groups: Programme[]; /** Name of the group to show, or null for every project. */ group?: string | null;
  scanning: boolean; links?: LinkReport; initialFilter?: Filter; onShowAll: () => void; onOpen: (path: string) => void; onNew?: () => void; /** Opens what AI tools drafted. */ onDrafts?: () => void;
}) {
  const [filter, setFilter] = useState<Filter>(initialFilter);
  const [sort, setSort] = useState<"active" | "name" | "progress">("active");
  const now = useNow();
  const questions = useQuestions(hidePrivate, onAnswered);
  const all = Object.entries(slots);
  // a group that was deleted or renamed shows every project
  const scope = useMemo(() => scopeOf(group === null ? null : { kind: "group", name: group }, groups, slots), [group, groups, slots]);
  const inScope = (path: string) => !scope || scope.paths.has(path);
  const here = all.flatMap(([path, s]) => (s.data && inScope(path) ? [s.data] : []));
  const unloaded = all.filter(([path, s]) => !s.data && inScope(path));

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
  const coming = unloaded.filter(([, s]) => s.loading).length;
  const held = unloaded.filter(([, s]) => notRead(s)).length;
  const missing = scope ? [...scope.paths].filter((path) => !slots[path]).length : 0;
  const [, filterName, filterAbout] = FILTERS.find(([k]) => k === filter)!;
  const noMatch = filter !== "all" && shown.length === 0 && here.length > 0 && !scanning;
  const clearFilter = <button type="button" className="linkbtn" onClick={(e) => { focusFilter(e.currentTarget.closest(".home")); setFilter("all"); }}>Clear filter</button>;

  return (
    <div className="home">
      <div className="pagehead">
        <h2 className="h2">Projects</h2>
        <div className="survey-acts">
          {onDrafts && <Button onClick={onDrafts}>AI drafts</Button>}
          {onNew && <Button variant="primary" leadingVisual={PlusIcon} onClick={onNew}>New project</Button>}
        </div>
      </div>
      {scope && (
        <div className="showing" role="status">
          <span>Showing <b>{scope.name}</b></span> <span aria-hidden="true">·</span> <button type="button" className="linkbtn" onClick={(e) => { focusFilter(e.currentTarget.closest(".home")); onShowAll(); }}>Show all</button>
        </div>
      )}

      <div className="toolbar">
        <label className="sort">Show: <Select id="project-show" value={filter} aria-describedby={filter === "all" ? undefined : "project-show-about"} onChange={(e) => setFilter(e.target.value as Filter)}>
          {FILTERS.map(([k, l, d]) => <Select.Option key={k} value={k} title={d}>{l}</Select.Option>)}
        </Select></label>
        <label className="sort">Sort <Select value={sort} onChange={(e) => setSort(e.target.value as typeof sort)}>
          <Select.Option value="active">Most active</Select.Option><Select.Option value="progress">Most done</Select.Option><Select.Option value="name">Name</Select.Option>
        </Select></label>
      </div>

      {filter !== "all" && <p className="muted small about" role="status"><span id="project-show-about">{filterAbout}</span> {!noMatch && clearFilter}</p>}

      {pending > 0 && <p className="muted">{coming > 0 ? `Reading ${coming} more…` : [pending > held && `${pending - held} could not be read`, held > 0 && `${held} not read before the pause`].filter(Boolean).join(" · ")}</p>}
      {all.length === 0 && !scanning && <div className="empty">No folders with <code>.git</code> or <code>.github</code> found in this folder.</div>}
      {noMatch && (
        <div className="empty" role="status">No {scope ? `repository in ${scope.name}` : "project"}{pending > 0 ? " that was read" : ""} matches “{filterName}”. {clearFilter}</div>
      )}
      {scope && here.length === 0 && pending === 0 && !scanning && <p className="muted">No checked-out repository of {scope.name} is in this scan.</p>}

      {scope && !scanning && missing > 0 && here.length > 0 && <p className="muted small">{missing} {missing === 1 ? "repository" : "repositories"} of {scope.name} {missing === 1 ? "is" : "are"} not checked out in this scan.</p>}

      <div className="grid projects">
        {shown.map((p) => <Card key={p.path} p={p} masked={hidePrivate && isPrivate(p)} badges={workBadges(work, p.path, now)} trouble={githubTrouble(p, notes[p.path]?.github)} warnings={[watchProblem(notes[p.path], now) ?? [], links ? warningsFor(links, p).map((w) => w.message) : []].flat()} failed={questions.failed} onAsk={questions.ask} onOpen={() => onOpen(p.path)} />)}
        {unloaded.map(([path, s]) => (
          <div key={path} className={`card skeleton${s.error ? " err" : ""}`}>{s.error ? <>Could not read<br /><span className="muted">{path.split("/").pop()}: {s.error}</span></> : <span className="muted">{path.split("/").pop()}…</span>}</div>
        ))}
      </div>
      {questions.dialog}
    </div>
  );
}

/** A project card. Clicking anywhere on it opens the project: the hit area of "Open" covers the card (see `.opens` in styles.css). */
export function Card({ p, masked = false, badges = [], trouble = [], warnings, failed = null, onAsk = () => {}, onOpen }: { /** The project whose answers could not be read. */ failed?: string | null; onAsk?: (p: Project) => void; p: Project; masked?: boolean; /** Sessions and runner jobs. */ badges?: Badge[]; /** Failed checks on GitHub, in words. */ trouble?: string[]; warnings: string[]; onOpen: () => void }) {
  const none = !hasRoadmap(p);
  const ends = looseEnds(p);
  // the counts below already say how many are blocked, so that is never repeated here
  const loose = ends.filter((r) => !r.endsWith(" blocked"));
  const missing = missingText(masked ? hideAnswers(p.readiness ?? []) : p.readiness);
  return (
    <div className="card pickable">
      <div className="card-top">
        <Ring percent={p.percent} size={64} empty={none} counts={p.counts} />
        <div className="card-title">
          <h3><button type="button" className="opens namebtn" aria-label={`Open ${p.name}`} onClick={onOpen}>{p.name}</button></h3>
        </div>
      </div>
      {/* Four parts in every card, empty or not: the grid lines each one up with its neighbours (see `.projects` in styles.css). */}
      <div className="card-status">
        {(badges.length > 0 || trouble.length > 0 || loose.length > 0 || missing || !!p.unanswered) && (
          <ul className="statuses" aria-label={`To do in ${p.name}`}>
            {badges.map((b) => <li key={b.text}><Label variant={b.variant}><span aria-hidden="true">{b.glyph}&nbsp;</span>{b.text}</Label></li>)}
            {trouble.length > 0 && <li className="loose"><Label variant="danger"><span aria-hidden="true">✕&nbsp;</span>Checks failed</Label> <span className="muted small">{trouble.join(", ")}</span></li>}
            {loose.length > 0 && <li className="loose"><Label variant="attention"><span aria-hidden="true">⚑&nbsp;</span>Loose ends</Label> <span className="muted small">{loose.join(", ")}</span></li>}
            {missing && <li className="loose"><Label variant="secondary"><span aria-hidden="true">◔&nbsp;</span>Not ready</Label> <span className="muted small">{missing}</span></li>}
            {!!p.unanswered && <li className="loose"><Unanswered p={p} masked={masked} failed={failed} onAsk={onAsk} /></li>}
          </ul>
        )}
      </div>
      <div className="card-work">
        {none ? (
          <p className="muted small">{p.noTracker ? <><b>No task list.</b> </> : null}No roadmap, backlog or in-progress file found. Add a <code>ROADMAP.md</code> or <code>TODO.md</code> with checkboxes.</p>
        ) : (
          <>
            <div className="pills">
              <Pill s="partial" n={p.counts.partial} /><Pill s="todo" n={p.counts.todo} />
              <Pill s="blocked" n={p.counts.blocked} /><Pill s="done" n={p.counts.done} />
            </div>
          </>
        )}
        {(p.agentic || !none) && (
          <ul className="statuses" aria-label={`About ${p.name}`}>
            {p.agentic && <li><AgentBadge agentic signals={p.signals} /></li>}
            {!none && <li><Label variant="secondary"><span aria-hidden="true">☰&nbsp;</span>Has a roadmap</Label></li>}
          </ul>
        )}
        {p.manifest?.state === "invalid" && <p className="muted small" role="alert">⚠ <code>.agentic/project.toml</code> was not used: {p.manifest.value}</p>}
        {warnings.map((w, i) => <p key={i} className="muted small" role="alert">⚠ {w}</p>)}
      </div>
      <div className="foot">
        <div className="meta">
          {p.git ? <span className="branch" title={`Current branch: ${p.branch ?? "detached"}`}>⑂ {p.branch ?? "detached"}</span> : <span title="Has .github but no .git">no git</span>}
          <span>{p.prs.length > 0 && <>{p.prs.length} PR{p.prs.length > 1 ? "s" : ""} · </>}{ago(p.lastCommitTs)}</span>
        </div>
      </div>
    </div>
  );
}
