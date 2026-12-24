import { useCallback, useMemo, useState } from "react";
import { Checkbox, FormControl, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import { notRead } from "../lib/watch";
import type { Remote } from "../lib/useRemote";
import type { Counts, LinkReport, Programme, Project } from "../lib/types";
import { ago, LANES, STATE_META } from "../lib/format";
import { MermaidView } from "./MermaidView";
import { Bar } from "./ui";
import { readPalette } from "../lib/mermaid";
import { drillDown, edgeNumber, edgeText, linkKey, orgMap } from "../lib/orgmap";
import { clashes, groupByOrg, isRemote, LOCAL_ORG, privacyLabel, pullsNote, pullsOf, shown, tally, visibilityOf } from "../lib/org";

interface Props {
  slots: Record<string, Slot>; groups: Programme[]; remote: Remote; useGh: boolean; scanning: boolean; links: LinkReport; themeTick: number; hidePrivate: boolean;
  onShowGroup: (name: string) => void; onOpen: (path: string) => void;
}

const N = ({ n, lane }: { n: number | null; lane?: string }) => <td className={`num ${lane ?? ""}`} data-zero={!n || undefined}>{n ?? <span title="Not read">–</span>}</td>;
const total = (c: Counts) => c.done + c.partial + c.todo + c.blocked;

/** The top of the app: one organization, its totals, and the repositories they add up from. Items are on Home and the project pages. */
export function OrgView({ slots, groups, remote, useGh, scanning, links, themeTick, hidePrivate, onShowGroup, onOpen: open }: Props) {
  // a repository that is not checked out has no folder or detail panel
  const onOpen = useCallback((path: string) => { if (!isRemote({ path })) open(path); }, [open]);
  const loaded = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const unread = Object.values(slots).filter((s) => !s.data).length;
  const coming = Object.values(slots).filter((s) => !s.data && s.loading).length;
  const held = Object.values(slots).filter(notRead).length;
  const orgs = useMemo(() => groupByOrg(loaded), [loaded]);
  const [name, setName] = useState<string | null>(null);
  // the one with most repositories until another is chosen
  const current = orgs.find(([o]) => o === name) ?? [...orgs].sort((a, b) => b[1].length - a[1].length)[0];
  const projects = useMemo<Project[]>(() => [...(current?.[1] ?? [])].sort((a, b) => a.name.localeCompare(b.name)), [current]);
  const sum = useMemo(() => tally(projects), [projects]);
  const shared = useMemo(() => clashes(projects), [projects]);
  const warnings = links.warnings.filter((w) => projects.some((p) => p.path === w.project));

  const [mapOpen, setMapOpen] = useState(false);
  if (!current) return <div className="empty">{scanning ? "Reading projects…" : "No projects scanned yet. Choose a folder above and select Scan."}</div>;
  const here = new Set(projects.map((p) => p.path));
  const note = pullsNote(projects, useGh);
  const nLinks = links.links.filter((l) => (l.fromPath && here.has(l.fromPath)) || (l.toPath && here.has(l.toPath))).length;

  return (
    <div className="orgview">
      <div className="orghead">
        <h2 className="lead">{current[0] === LOCAL_ORG ? "No organization" : current[0]}</h2>
        {orgs.length > 1 && (
          <label className="sort">Organization <Select value={current[0]} onChange={(e) => setName(e.target.value)}>
            {orgs.map(([o, ps]) => <Select.Option key={o} value={o}>{o === LOCAL_ORG ? "No organization" : o} ({ps.length})</Select.Option>)}
          </Select></label>
        )}
      </div>

      {unread > 0 && <p className="muted small" role="status">{coming > 0 ? `Reading ${coming} more, so these numbers may still change.` : `${unread} of the scanned folders ${held === unread ? "were not read before the pause" : "could not be read"} and ${unread === 1 ? "is" : "are"} not counted.`}</p>}
      {shared.map((c) => <p key={c.surface} className="small" role="alert">⚠ {c.projects.join(" and ")} are both marked as working on {hidePrivate && c.private ? "the same area" : <b>{c.surface}</b>}.</p>)}
      {warnings.map((w, i) => <p key={i} className="small" role="alert">⚠ <b>{projects.find((p) => p.path === w.project)?.name}</b>: {w.message}</p>)}

      {/* One table: the organization's numbers sit at the head of the columns they add up. */}
      <div className="panel orgtable">
        <table aria-label={`Repositories of ${current[0]}`}>
          <thead>
            <tr><th scope="col">Repository</th><th scope="col" className="prog">Progress</th>{LANES.map((s) => <th key={s} scope="col" className="num">{STATE_META[s].label}</th>)}<th scope="col" className="num">Open PRs</th><th scope="col" className="num when">Last commit</th></tr>
            <tr className="all">
              <th scope="row">{projects.length} {projects.length === 1 ? "repository" : "repositories"}</th>
              <td className="prog"><Progress counts={sum} percent={sum.percent} /></td>
              {LANES.map((s) => <N key={s} n={sum.percent === null ? null : sum[s]} lane={STATE_META[s].lane} />)}
              <N n={sum.prsUnknown === projects.length ? null : sum.prs} />
              <td className="when" />
            </tr>
          </thead>
          <tbody>
            {projects.map((p) => {
              const away = isRemote(p);
              const tracked = total(p.counts) > 0;
              const privacy = privacyLabel(visibilityOf(p));
              const inGroups = groups.filter((g) => g.projects.includes(p.path));
              return (
                <tr key={p.path} className={away ? undefined : "openable"} onClick={() => onOpen(p.path)}>
                  <th scope="row">
                    {away ? <span className="repo">{p.name}</span> : <button type="button" className="repo" aria-label={`Open ${p.name}`} onClick={(e) => { e.stopPropagation(); onOpen(p.path); }}>{p.name}</button>}
                    <span className="about">
                      {inGroups.map((g) => <button key={g.name} type="button" className="linkbtn" aria-label={`See the projects in ${g.name}`} onClick={(e) => { e.stopPropagation(); onShowGroup(g.name); }}>{g.name}</button>)}
                      {privacy && <span>{privacy}</span>}
                      {away && <span>not checked out</span>}
                    </span>
                  </th>
                  <td className="prog">{tracked ? <Progress counts={p.counts} percent={p.percent} /> : <span className="muted small">No task list</span>}</td>
                  {LANES.map((s) => <N key={s} n={tracked ? p.counts[s] : null} lane={STATE_META[s].lane} />)}
                  <N n={pullsOf(p)} />
                  <td className="num when">{p.lastCommitTs ? ago(p.lastCommitTs) : "–"}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {note && <p className="muted small">{note}</p>}

      {(nLinks > 0 || projects.length > 1) && (
        <details className="band" open={mapOpen} onToggle={(e) => setMapOpen(e.currentTarget.open)}>
          <summary><b>Map</b> <span className="muted small">{nLinks === 0 ? "No links between these repositories found" : `${nLinks} ${nLinks === 1 ? "link" : "links"} between repositories`}</span></summary>
          {mapOpen && <RepoMap key={current[0]} projects={projects} loaded={loaded} links={links} themeTick={themeTick} hidePrivate={hidePrivate} onOpen={onOpen} />}
        </details>
      )}

      {current[0] !== LOCAL_ORG && (
        <FormControl layout="horizontal" disabled={!useGh}>
          <Checkbox checked={remote.orgs.some((o) => o.toLowerCase() === current[0].toLowerCase())} disabled={!useGh} onChange={(e) => remote.setOrg(current[0], e.target.checked)} />
          <FormControl.Label>Include linked repositories that are not checked out</FormControl.Label>
          <FormControl.Caption>
            {useGh ? "Reads their project file and task lists from GitHub. Nothing is changed." : "Needs GitHub PRs turned on."}
            {remote.unreadable > 0 && ` ${remote.unreadable} could not be read.`}
            {remote.skipped > 0 && ` ${remote.skipped} left unread (limit reached).`}
          </FormControl.Caption>
        </FormControl>
      )}
    </div>
  );
}

function Progress({ counts, percent }: { counts: Counts; percent: number | null }) {
  return <div className="progress"><Bar counts={counts} /><span>{percent === null ? "–" : `${percent}%`}</span></div>;
}

/** The diagram of repositories and links, drawn only while its section is open. */
function RepoMap({ projects, loaded, links, themeTick, hidePrivate, onOpen }: { projects: Project[]; loaded: Project[]; onOpen: (path: string) => void } & Pick<Props, "links" | "themeTick" | "hidePrivate">) {
  const [expanded, setExpanded] = useState<string>("");
  const [picked, setPicked] = useState<string | null>(null);
  const map = useMemo(() => orgMap(projects, loaded, links, readPalette(), { expanded: expanded || null }), [projects, loaded, links, expanded, themeTick]);
  const build = useCallback(() => map.code, [map]);
  const onNode = useCallback((id: string) => { const n = map.nodes[id]; if (n?.path) onOpen(n.path); }, [map, onOpen]);
  const onEdgeLabel = useCallback((t: string) => { const n = edgeNumber(t); const e = map.edges.find((x) => x.n === n); setPicked(e ? linkKey(e.link) : null); }, [map]);
  const drill = picked ? map.edges.find((e) => linkKey(e.link) === picked) : undefined;
  const detail = useMemo(() => (drill ? drillDown(drill.link, loaded) : null), [drill, loaded]);

  return (
    <>
      <div className="toolbar">
        <label className="sort">Show documents for <Select value={expanded} onChange={(e) => setExpanded(e.target.value)}>
          <Select.Option value="">no repository</Select.Option>
          {projects.map((p) => <Select.Option key={p.path} value={p.path}>{p.name}</Select.Option>)}
        </Select></label>
        <span className="muted small">Solid arrows are declared, dashed ones are inferred. Select a box to open the project, or a link to see what is behind it.</span>
      </div>
      <MermaidView build={build} themeTick={themeTick} onNode={onNode} onEdgeLabel={onEdgeLabel} />
      <ol className="links">
        {map.edges.map((e) => (
          <li key={e.n}>
            <button className="linkbtn" aria-pressed={picked === linkKey(e.link)} onClick={() => setPicked(picked === linkKey(e.link) ? null : linkKey(e.link))}>
              {edgeText(e)}: {e.link.from} → {e.link.to}{e.link.inferred ? " (inferred)" : ""}
            </button>
          </li>
        ))}
      </ol>
      {detail && drill && (
        <section className="drill" aria-label="Behind this link">
          <h3 className="h3">{detail.sentence}</h3>
          <p className="small"><b>In {drill.link.from}</b></p>
          <ul className="small">{detail.from.map((f, i) => <li key={i}>{!(hidePrivate && f.private) && <code>{f.file}{f.line ? `:${f.line}` : ""} </code>}{f.note}</li>)}</ul>
          <p className="small"><b>In {drill.link.to}</b>{detail.to.project ? "" : " — not scanned, nothing to show"}</p>
          {detail.to.project && (
            <ul className="small">
              {detail.to.rows.map((r, i) => <li key={i}>{!(hidePrivate && r.private) && <code>{r.file}:{r.line} </code>}{shown({ text: r.text, private: r.private, rowId: r.rowId }, hidePrivate)}</li>)}
              {detail.to.files.map((f) => <li key={f}><code>{f}</code> task list file</li>)}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
