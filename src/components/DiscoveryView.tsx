import { useEffect, useState } from "react";
import { Button } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import template from "../../crates/project-core/src/discovery_template.md?raw";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { discoveryCards, fileNote, type Discovery } from "../lib/discovery";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

/** Define, Discovery: who has which problem and how to try the riskiest assumption, as the project's `DISCOVERY.md` says it. Read only. */
export function DiscoveryView({ p, masked }: { p: Project; masked: boolean }) {
  const [page, setPage] = useState<Discovery | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.discovery(p.path).then((d) => { if (live) { setPage(d); setErr(null); } }, (e) => { if (live) { setPage(null); setErr(String((e as Error)?.message ?? e)); } });
    return () => { live = false; };
  }, [p, remote]);
  return (
    <section className="panel" aria-label="Discovery">
      <div className="ph"><h2>Discovery</h2></div>
      <p className="pnote">Read from the project's <code>DISCOVERY.md</code> or <code>docs/DISCOVERY.md</code>. To change it, change the file. The app does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports.</p>
      {remote && <p className="pnote">This repository is not checked out here, so its discovery file was not read.</p>}
      {err !== null && <p className="pnote" role="alert">The page could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {!remote && !page && err === null && <p className="pnote" role="status">Reading…</p>}
      {!remote && page && <DiscoveryBody page={page} masked={masked} />}
    </section>
  );
}

/** With a file there already, a second one would hide it: say what to do in that one. */
function templateSummary({ file, parts }: Discovery): string {
  if (!file) return "Template for DISCOVERY.md";
  return parts.some((e) => e.line === null)
    ? `Template: add the headings that are missing to ${file}, and make no second file`
    : `Template: write below the empty headings in ${file}, and make no second file`;
}

/** Without the effect that reads, so it renders in a test. */
export function DiscoveryBody({ page, masked }: { page: Discovery; masked: boolean }) {
  const c = useCopy();
  const note = fileNote(page);
  const cards = discoveryCards(page, masked);
  return (
    <>
      {note && <p className="pnote" role="note">{note}</p>}
      {masked && <p className="pnote">🔒 {UNLOCK} to read the page. This hides it on this screen only.</p>}
      <div className="briefparts">
        {cards.map((v) => (
          <section key={v.id} aria-label={v.label}>
            <h3>{v.label}</h3>
            {v.none && <p className="muted">{v.none}</p>}
            {v.text && <p className="dtext">{v.text}</p>}
            {v.cut && <p className="muted small">Shortened: the file says more.</p>}
            {v.where && <p className="muted small"><code>{v.where}</code></p>}
          </section>
        ))}
      </div>
      {!page.unread && cards.some((v) => v.none) && (
        <details className="dtemplate">
          <summary>{templateSummary(page)}</summary>
          <pre className="starterbox" tabIndex={0}>{template}</pre>
          <div className="actions">
            <Button leadingVisual={CopyIcon} onClick={() => c.copy(template, template)}>{c.done === template ? "Copied ✓" : "Copy template"}</Button>
          </div>
        </details>
      )}
    </>
  );
}
