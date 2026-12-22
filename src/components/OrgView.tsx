import { useCallback, useEffect, useMemo, useState } from "react";
import { Checkbox, FormControl, Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { Remote } from "../lib/useRemote";
import type { EvidenceInfo, LinkReport, Project, WorktreeEvidenceRow } from "../lib/types";
import { api } from "../lib/api";
import { verdictOf } from "../lib/format";
import { MermaidView } from "./MermaidView";
import { readPalette } from "../lib/mermaid";
import { drillDown, edgeNumber, edgeText, linkKey, orgMap } from "../lib/orgmap";
import { blocked, groupByOrg, isRemote, LOCAL_ORG, inFlight, linksFor, linkText, needsYou, nextUp, privacyLabel, shown, withEvidence, type OrgRow } from "../lib/org";

interface Props { slots: Record<string, Slot>; remote: Remote; useGh: boolean; links: LinkReport; themeTick: number; hidePrivate: boolean; onOpen: (path: string, itemId?: string) => void }

/** The verdict for a worktree and, unless the row is masked, why. Advice only. */
function Verdict({ e, masked }: { e: EvidenceInfo; masked: boolean }) {
  const v = verdictOf(e.verdict);
  return (
    <span className="small verdict" data-tone={v.tone}>
      <span aria-hidden="true">{v.glyph}</span> Worktree evidence: {v.text}
      {!masked && e.reasons.length > 0 && <span className="muted"> · {e.reasons.join("; ")}</span>}
    </span>
  );
}

function RowButton({ r, hide, onOpen, note, evidence }: { r: OrgRow; hide: boolean; onOpen: Props["onOpen"]; note?: string; evidence?: EvidenceInfo }) {
  const text = shown(r, hide);
  const masked = hide && r.private;
  const remote = isRemote(r);
  return (
    <li>
      <button disabled={remote} title={remote ? "Not checked out: there is no folder to open" : undefined} onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>
        <span className="proj">{r.project}{remote && <> · remote, not checked out</>}{r.private && <> · 🔒 {privacyLabel(r.visibility)}</>}{r.priority && <> · {r.priority}</>}</span>
        <span className="txt">{text}</span>
        {!masked && <span className="muted small">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {note && <span className="muted small">{note}</span>}
        {evidence && <Verdict e={evidence} masked={masked} />}
        {r.blocks.length > 0 && <span className="small">Blocks {r.blocks.length}: {r.blocks.slice(0, 3).map((b) => b.project).join(", ")}{r.blocks.length > 3 ? "…" : ""}</span>}
      </button>
    </li>
  );
}

function Band({ glyph, word, count, children }: { glyph: string; word: string; count: number; children: React.ReactNode }) {
  return (
    <details className="band" open={count > 0 && count <= 6}>
      <summary><span aria-hidden="true">{glyph}</span> <b>{count}</b> {word}</summary>
      {count === 0 ? <p className="muted small">Nothing here.</p> : children}
    </details>
  );
}

export function OrgView({ slots, remote, useGh, links, themeTick, hidePrivate, onOpen: open }: Props) {
  // a repository that is not checked out has no folder or detail panel
  const onOpen = useCallback((path: string, item?: string) => { if (!isRemote({ path })) open(path, item); }, [open]);
  const loaded = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const orgs = useMemo(() => groupByOrg(loaded), [loaded]);
  const [name, setName] = useState<string | null>(null);
  const current = orgs.find(([o]) => o === name) ?? orgs[0];
  const projects: Project[] = current?.[1] ?? [];

  const need = useMemo(() => needsYou(projects), [projects]);
  const held = useMemo(() => blocked(projects), [projects]);
  const [evidence, setEvidence] = useState<Record<string, WorktreeEvidenceRow[]>>({});
  useEffect(() => {
    // Read the verdicts of this org's worktrees once per org, off the main path; a failure just shows no verdict.
    let live = true;
    for (const p of projects) {
      if (!p.git || p.prs.length === 0) continue;
      api.worktreeEvidence(p.path).then((rows) => { if (live) setEvidence((m) => ({ ...m, [p.path]: rows })); }).catch(() => {});
    }
    return () => { live = false; };
  }, [projects]);
  const flight = useMemo(() => withEvidence(inFlight(projects), evidence), [projects, evidence]);
  const next = useMemo(() => nextUp(projects), [projects]);
  const orgLinks = useMemo(() => linksFor(links, projects), [links, projects]);
  const orgWarnings = links.warnings.filter((w) => projects.some((p) => p.path === w.project));

  const [expanded, setExpanded] = useState<string>("");
  const [picked, setPicked] = useState<string | null>(null);
  useEffect(() => { setExpanded(""); setPicked(null); }, [current?.[0]]);
  const map = useMemo(() => orgMap(projects, loaded, links, readPalette(), { expanded: expanded || null }), [projects, loaded, links, expanded, themeTick]);
  const build = useCallback(() => map.code, [map]);
  const onNode = useCallback((id: string) => { const n = map.nodes[id]; if (n?.path) onOpen(n.path); }, [map, onOpen]);
  const onEdgeLabel = useCallback((t: string) => { const n = edgeNumber(t); const e = map.edges.find((x) => x.n === n); setPicked(e ? linkKey(e.link) : null); }, [map]);
  const drill = picked ? map.edges.find((e) => linkKey(e.link) === picked) : undefined;
  const detail = useMemo(() => (drill ? drillDown(drill.link, loaded) : null), [drill, loaded]);

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const blockedCount = held.reduce((n, g) => n + g.rows.length, 0);

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">{current[0]} <span className="muted small">{projects.length} {projects.length === 1 ? "repository" : "repositories"}</span></h2>
        {current[0] !== LOCAL_ORG && (
          <FormControl layout="horizontal" disabled={!useGh}>
            <Checkbox checked={remote.orgs.some((o) => o.toLowerCase() === current[0].toLowerCase())} disabled={!useGh} onChange={(e) => remote.setOrg(current[0], e.target.checked)} />
            <FormControl.Label>Read repositories that are not checked out</FormControl.Label>
            <FormControl.Caption>
              {useGh ? "Asks GitHub through gh for the project file and task lists of repositories this organization links to. Read-only; off until you turn it on." : "Needs GitHub PRs turned on."}
              {remote.unreadable > 0 && ` ${remote.unreadable} could not be read and stay as placeholders.`}
              {remote.skipped > 0 && ` ${remote.skipped} left unread (limit reached).`}
            </FormControl.Caption>
          </FormControl>
        )}
        {orgs.length > 1 && (
          <label className="sort">Organization <Select size="small" value={current[0]} onChange={(e) => setName(e.target.value)}>
            {orgs.map(([o, ps]) => <Select.Option key={o} value={o}>{o} ({ps.length})</Select.Option>)}
          </Select></label>
        )}
      </div>

      <Band glyph="✋" word="need you" count={need.length}>
        <ul className="flight">{need.map((r, i) => <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen} note={r.why} />)}</ul>
      </Band>

      <Band glyph="⛔" word="blocked" count={blockedCount}>
        {held.map((g) => (
          <div key={g.by}>
            <h3 className="h3">{g.rows.length} held by {g.by}</h3>
            <ul className="flight">{g.rows.map((r, i) => <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen} />)}</ul>
          </div>
        ))}
      </Band>

      <Band glyph="▶" word="in progress" count={flight.length}>
        <ul className="flight">
          {flight.map((r, i) => (
            <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen} evidence={r.evidence}
              note={r.clash ? `⚠ works on the same area as ${r.clash.join(", ")}` : r.kind === "claim" ? "marked as being worked on" : r.kind === "pr" ? "pull request" : "partly done"} />
          ))}
        </ul>
      </Band>

      {orgWarnings.length > 0 && (
        <div role="alert">{orgWarnings.map((w, i) => <p key={i} className="small">⚠ <b>{projects.find((p) => p.path === w.project)?.name}</b>: {w.message}</p>)}</div>
      )}

      <Band glyph="🔗" word="links between repositories" count={orgLinks.length}>
        <ul className="links">
          {orgLinks.map((l, i) => (
            <li key={i}>
              <span>{linkText(l)}</span>
              {!l.toPath && <span className="muted small"> · not scanned</span>}
              <span className="muted small"> · {l.evidence.length} {l.evidence.length === 1 ? "reference" : "references"}</span>
            </li>
          ))}
        </ul>
      </Band>

      {(orgLinks.length > 0 || projects.length > 1) && (
        <details className="band" open>
          <summary><span aria-hidden="true">🗺</span> <b>Map</b> of repositories and links</summary>
          <div className="toolbar">
            <label className="sort">Show documents for <Select size="small" value={expanded} onChange={(e) => setExpanded(e.target.value)}>
              <Select.Option value="">no repository</Select.Option>
              {projects.map((p) => <Select.Option key={p.path} value={p.path}>{p.name}</Select.Option>)}
            </Select></label>
            <span className="muted small">Solid arrows are declared, dashed ones are inferred. Select a box to open the project, an arrow label or a link below to see what is behind it.</span>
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
        </details>
      )}

      <Band glyph="⏭" word="next up" count={next.length}>
        <ul className="flight">{next.map((r, i) => <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen} />)}</ul>
      </Band>
    </div>
  );
}
