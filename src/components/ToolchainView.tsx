import { useState } from "react";
import { Button, Flash } from "@primer/react";
import { api } from "../lib/api";
import { buildGraph, COLUMNS, EDGE_WORDS, edgePath, EXAMPLE, litEdge, nodeX, nodeY, NODE, size, type EdgeKind } from "../lib/toolchain";
import type { Project, ToolchainReport } from "../lib/types";
import { useCopy } from "./ui";
import { githubProblem, LIFETIME_MS, MOVING_MS, pageStamp, localStamp } from "../lib/cache";
import { useCached } from "../lib/useCached";
import { Freshness } from "./Freshness";

export function ToolchainView({ p, useGh, masked }: { p: Project; useGh: boolean; masked: boolean }) {
  const { entry, refresh } = useCached<ToolchainReport>(p.remoteOnly ? null : `toolchain:${useGh}:${p.path}`, {
    scope: p.path,
    stamp: pageStamp(p),
    local: localStamp(p),
    lifetime: p.prs.length ? MOVING_MS : LIFETIME_MS,
    read: (ask) => api.toolchain(p, useGh, ask).then((value) => ({ value, readAt: value.readAt, problem: githubProblem(value.github) })),
  });
  if (p.remoteOnly) return <p className="muted">This repository is not checked out, so there are no files to read.</p>;
  return (
    <>
      <Freshness entry={entry} onRefresh={refresh} />
      {entry.error && <Flash variant="danger">{masked ? "The toolchain could not be read." : entry.error}</Flash>}
      {!entry.value && entry.busy && <p className="muted" role="status">Reading the toolchain…</p>}
      {entry.value && <ToolchainGraph report={entry.value} masked={masked} />}
    </>
  );
}

function Example() {
  const c = useCopy();
  return (
    <>
      <p className="muted small">List the tools this project needs in <code>.agentic/project.toml</code>. MCP servers in <code>.mcp.json</code> show up by themselves, and so do languages with a file such as <code>Cargo.toml</code> or <code>package.json</code>.</p>
      <pre className="starterbox" tabIndex={0}>{EXAMPLE}</pre>
      <Button size="small" onClick={() => c.copy("tools", EXAMPLE)}>{c.done === "tools" ? "Copied ✓" : "Copy example"}</Button>
    </>
  );
}

const LEGEND: [EdgeKind, string][] = [["history", "Read from git history"], ["setup", "Set up in the project, not proof of use"], ["missing", "Missing"]];

/** Plain elements only apart from buttons, so it renders in a test. */
export function ToolchainGraph({ report, masked, initial = null }: { report: ToolchainReport; masked: boolean; initial?: string | null }) {
  const [selected, setSelected] = useState<string | null>(initial);
  const g = buildGraph(report, masked);
  const { w, h } = size(g);
  const byId = new Map(g.nodes.map((n) => [n.id, n]));
  const picked = selected ? byId.get(selected) : undefined;
  // what a node says, for the hover text and screen readers
  const said = (n: (typeof g.nodes)[number]) => (n.file ? `${n.status}, ${n.file.dir}${n.file.name}` : n.status);
  const named = (id: string) => { const n = byId.get(id)!; return `${n.kicker} ${n.name}`; };
  const notes = [
    ...report.warnings,
    ...(report.more ? [`${report.more} more branches and pull requests are not drawn.`] : []),
    ...(report.github === "partial" || report.github.startsWith("error") ? ["GitHub could not be read in full, so some pull requests may be missing."] : []),
  ];

  if (g.nodes.length === 0)
    return (
      <div className="box tc">
        {notes.map((n) => <p key={n} className="muted small">⚠ {n}</p>)}
        <h2 className="h2">Nothing to show yet</h2>
        <Example />
      </div>
    );

  return (
    <div className="tc">
      {g.banner && (
        <div className="tc-banner" role="status">
          <span>⚠ {g.banner.text}</span>
          <Button onClick={() => setSelected(g.banner!.node)}>How to set it up</Button>
        </div>
      )}
      {notes.map((n) => <p key={n} className="muted small">⚠ {n}</p>)}
      <div className="tc-scroll" tabIndex={0} role="group" aria-label="Toolchain diagram, scrolls sideways">
        <div className="tc-canvas" style={{ width: w, height: h }}>
          {COLUMNS.map((c, i) => <span key={c} className="tc-col" style={{ left: nodeX(i) }} aria-hidden="true">{c}</span>)}
          <svg width={w} height={h} aria-hidden="true">
            {g.edges.map((e) => (
              <path key={`${e.from} ${e.to}`} className={`tc-edge ${e.kind}${selected && picked ? (litEdge(e, selected) ? " lit" : " dim") : ""}`} d={edgePath(byId.get(e.from)!, byId.get(e.to)!)} />
            ))}
          </svg>
          {g.nodes.map((n) => (
            <button key={n.id} type="button" className={`tc-node ${n.tone}${n.file ? " has-file" : ""}`} style={{ left: nodeX(n.col), top: nodeY(n.row), width: NODE.w, height: NODE.h }}
              aria-pressed={selected === n.id} aria-label={`${n.kicker} ${n.name}, ${said(n)}`} title={`${n.name}\n${said(n)}`}
              onClick={() => setSelected(selected === n.id ? null : n.id)}>
              <span className="tc-kicker">{n.kicker}</span><b>{n.name}</b><span className="tc-status">{n.status}</span>
              {n.file && <span className="tc-file">{n.file.dir && <span>{n.file.dir}</span>}<span>{n.file.name}</span></span>}
            </button>
          ))}
        </div>
      </div>
      <ul className="tc-legend">
        {LEGEND.map(([k, label]) => <li key={k}><svg width="28" height="4" aria-hidden="true"><path className={`tc-edge ${k}`} d="M0 2H28" /></svg>{label}</li>)}
      </ul>
      {picked && (
        <section className="tc-detail" aria-label={`Details of ${picked.name}`} aria-live="polite">
          <h2>{picked.name}</h2>
          <dl>{picked.details.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
          <div className="actions">
            {picked.url && <Button variant="primary" onClick={() => api.openUrl(picked.url!)}>Open pull request</Button>}
            <Button onClick={() => setSelected(null)}>Close</Button>
          </div>
        </section>
      )}
      {!report.tools.some((t) => t.detected || t.declared) && <details className="starter"><summary>Add tools to this picture</summary><Example /></details>}
      <div className="tl-sr">
        <h2>Toolchain as a list</h2>
        <ul>{g.nodes.map((n) => <li key={n.id}>{COLUMNS[n.col]}: {n.kicker} {n.name}, {said(n)}</li>)}</ul>
        <h3>Links</h3>
        <ul>{g.edges.map((e) => <li key={`${e.from} ${e.to}`}>{named(e.from)} to {named(e.to)}: {EDGE_WORDS[e.kind]}</li>)}</ul>
      </div>
    </div>
  );
}
