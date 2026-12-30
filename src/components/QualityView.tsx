import { useEffect, useState } from "react";
import { Button } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { areas, kindLabel, notes, type Quality } from "../lib/quality";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

/** Define, Quality bar: what an app of this kind should meet, and what the project says it has done. Read only. */
export function QualityView({ p, masked, onReadiness }: { p: Project; masked: boolean; onReadiness: () => void }) {
  const [page, setPage] = useState<Quality | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.quality(p).then((q) => { if (live) { setPage(q); setErr(null); } }, (e) => { if (live) { setPage(null); setErr(String((e as Error)?.message ?? e)); } });
    return () => { live = false; };
  }, [p, remote]);
  return (
    <section className="panel" aria-label="Quality bar">
      <div className="ph"><h2>Quality bar</h2></div>
      <p className="pnote">A short built-in list for the kind of app. The app runs none of these checks: a tick is what the project's <code>QUALITY.md</code> or <code>docs/QUALITY.md</code> says. The app does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports.</p>
      {remote && <p className="pnote">This repository is not checked out here, so its quality file was not read.</p>}
      {err !== null && <p className="pnote" role="alert">The page could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {!remote && !page && err === null && <p className="pnote" role="status">Reading…</p>}
      {!remote && page && <QualityBody page={page} masked={masked} onReadiness={onReadiness} />}
    </section>
  );
}

/** Without the effect that reads, so it renders in a test. */
export function QualityBody({ page, masked, onReadiness }: { page: Quality; masked: boolean; onReadiness: () => void }) {
  const c = useCopy();
  if (page.kind === null) {
    return (
      <>
        <p className="pnote" role="note">The kind of app is not known, so there are no checks to show. Pick one for “What kind of app is it?” under Define, Readiness. An answer in your own words picks none.</p>
        <div className="actions"><Button onClick={onReadiness}>Open Readiness</Button></div>
      </>
    );
  }
  return (
    <>
      <p className="pnote">Kind of app: <b>{kindLabel(page.kind)}</b></p>
      {notes(page).map((n) => <p key={n} className="pnote" role="note">{n}</p>)}
      {masked && page.checks.some((x) => x.note !== null) && <p className="pnote">🔒 {UNLOCK} to read the file's notes. This hides them on this screen only.</p>}
      <div className="briefparts">
        {areas(page, masked).map((a) => (
          <section key={a.area} aria-label={a.label}>
            <h3>{a.label}</h3>
            <ul>
              {a.rows.map((r) => (
                <li key={r.id}>
                  <p>{r.done ? "✓ " : "○ "}{r.text}</p>
                  <p className="muted small">{r.state} · <code>{r.id}</code>{r.where && <> · <code>{r.where}</code></>}</p>
                  {r.note && <p className="dtext">{r.note}</p>}
                  {r.cut && <p className="muted small">Shortened: the file says more.</p>}
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      {!page.unread && page.template !== "" && (
        <details className="dtemplate">
          <summary>{page.file === null ? "Template for QUALITY.md" : `Template: the lines that are missing from ${page.file}, to add to it. Make no second file`}</summary>
          <pre className="starterbox" tabIndex={0}>{page.template}</pre>
          <div className="actions">
            <Button leadingVisual={CopyIcon} onClick={() => c.copy(page.template, page.template)}>{c.done === page.template ? "Copied ✓" : "Copy template"}</Button>
          </div>
        </details>
      )}
    </>
  );
}
