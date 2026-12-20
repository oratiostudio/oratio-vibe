import { useMemo, useState } from "react";
import { Select } from "@primer/react";
import type { Slot } from "../lib/useProjects";
import type { LinkReport, Project } from "../lib/types";
import { blocked, groupByOrg, inFlight, linksFor, linkText, needsYou, nextUp, shown, type OrgRow } from "../lib/org";

interface Props { slots: Record<string, Slot>; links: LinkReport; hidePrivate: boolean; onOpen: (path: string, itemId?: string) => void }

function RowButton({ r, hide, onOpen, note }: { r: OrgRow; hide: boolean; onOpen: Props["onOpen"]; note?: string }) {
  const text = shown(r, hide);
  const masked = hide && r.private;
  return (
    <li>
      <button onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>
        <span className="proj">{r.project}{r.private && <> · 🔒 private</>}{r.priority && <> · {r.priority}</>}</span>
        <span className="txt">{text}</span>
        {!masked && <span className="muted small">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {note && <span className="muted small">{note}</span>}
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

export function OrgView({ slots, links, hidePrivate, onOpen }: Props) {
  const loaded = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const orgs = useMemo(() => groupByOrg(loaded), [loaded]);
  const [name, setName] = useState<string | null>(null);
  const current = orgs.find(([o]) => o === name) ?? orgs[0];
  const projects: Project[] = current?.[1] ?? [];

  const need = useMemo(() => needsYou(projects), [projects]);
  const held = useMemo(() => blocked(projects), [projects]);
  const flight = useMemo(() => inFlight(projects), [projects]);
  const next = useMemo(() => nextUp(projects), [projects]);
  const orgLinks = useMemo(() => linksFor(links, projects), [links, projects]);
  const orgWarnings = links.warnings.filter((w) => projects.some((p) => p.path === w.project));

  if (!current) return <div className="empty">No projects scanned yet.</div>;
  const blockedCount = held.reduce((n, g) => n + g.rows.length, 0);

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">{current[0]} <span className="muted small">{projects.length} {projects.length === 1 ? "repository" : "repositories"}</span></h2>
        {orgs.length > 1 && (
          <label className="sort">Org <Select size="small" value={current[0]} onChange={(e) => setName(e.target.value)}>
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

      <Band glyph="▶" word="in flight" count={flight.length}>
        <ul className="flight">
          {flight.map((r, i) => (
            <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen}
              note={r.clash ? `⚠ same surface as ${r.clash.join(", ")}` : r.kind === "claim" ? "claim" : r.kind === "pr" ? "pull request" : "partly done"} />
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

      <Band glyph="⏭" word="next up" count={next.length}>
        <ul className="flight">{next.map((r, i) => <RowButton key={i} r={r} hide={hidePrivate} onOpen={onOpen} />)}</ul>
      </Band>
    </div>
  );
}
