import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { AGENT_NAMES, CONFIDENCE } from "../lib/agents";
import { ATTENTION, BOT_NAMES, BOTS, checksOf, howText, MERGED, PEOPLE } from "../lib/landed";
import { FLAGS } from "../lib/live";
import { HIDDEN_TEXT } from "../lib/org";
import { addRecordPage, auditRange, correctionLines, itemsText, limitsText, localDay, presetDays, PRESETS, problemTexts, savedText, type RangePreset, type RecordEntry } from "../lib/record";
import type { AgentConfidence, AuditExport, Project, PullFlagKind, RecordPage, RecordStatus } from "../lib/types";
import { Said } from "./LandedView";

/** What is saved, where, and what could not be read. */
export function RecordLine({ status }: { status: RecordStatus }) {
  return (
    <div className="ld-record small">
      <p>{savedText(status)}</p>
      {problemTexts(status).map((t) => <p key={t} role="status">⚠ {t}</p>)}
      <details>
        <summary>About the saved record</summary>
        {status.file && <p>The file: <code>{status.file}</code></p>}
        <p>It keeps titles, pull request numbers, commit ids, checks, reviews, linked item ids, agent signs and run approvals. It keeps no descriptions, file contents, money or account names.</p>
        <p>It is one computer's copy and is not tamper-proof: anyone who can use this computer account can edit it.</p>
        <p>The app never deletes it, and "Delete every cost record" leaves it alone. To delete it, close the app and delete that file, and the .lock file beside it, by hand. Exported audit records are separate files in the audit-exports folder.</p>
      </details>
    </div>
  );
}

const day = (when: string) => localDay(new Date(when));

/** One recorded change or approval. Plain elements only, so it renders in a test. */
export function SavedEntry({ e, branch, masked }: { e: RecordEntry; branch: string | null; masked: boolean }) {
  if (e.kind === "approval") {
    return (
      <li>
        <details>
          <summary className="ld-row">
            <span className="ld-title">Run approved: {e.items.length} {e.items.length === 1 ? "item" : "items"}</span>
            <span className="ld-meta"><span>{day(e.approvedAt)}</span>{e.held > 0 && <span>{e.held} held back</span>}{e.imported && <span>Copied from an earlier run record</span>}</span>
          </summary>
          <dl className="facts ld-more">
            <dt>Run</dt><dd><code>{e.runId}</code></dd>
            <dt>Items</dt><dd>{itemsText(e.items.map((i) => i.id)) || "None"}</dd>
            <dt>Limits asked</dt><dd>{limitsText(e.limits)}</dd>
          </dl>
        </details>
      </li>
    );
  }
  const flags = Object.entries(e.files?.flags ?? {}) as [PullFlagKind, number][];
  const agents = [...new Set(e.agents.map((a) => AGENT_NAMES[a.agent]))].join(", ");
  const ids = itemsText(e.items.map((i) => i.id));
  const after = e.failedAfterMerge === true;
  return (
    <li>
      <details>
        <summary className="ld-row">
          <span className="ld-title">{masked ? HIDDEN_TEXT : e.title || "(no title)"}</span>
          <span className="ld-meta">
            {e.attention.length > 0 && <b data-tone={e.attention.includes("checksFailed") || after ? "bad" : "warn"}><span aria-hidden="true">⚠</span> Needs a look: {e.attention.map((a) => ATTENTION[a].toLowerCase()).join(", ")}</b>}
            <span>{e.when === null ? "date unknown" : localDay(new Date(e.when * 1000))}</span>
            <span>{howText(e.how, branch, masked)}</span>
            <Said m={checksOf(e.how.kind, e.checks)} />
            <Said m={PEOPLE[e.reviewPeople] ?? PEOPLE.unknown} />
            {agents && <span><span aria-hidden="true">🤖</span> {agents}</span>}
            {ids && <span>{ids}</span>}
            {e.partOf && <span>Later seen as part of <code>{e.partOf.slice(0, 7)}</code></span>}
            {e.corrections.length > 0 && <span>{e.corrections.length} {e.corrections.length === 1 ? "correction" : "corrections"}</span>}
          </span>
        </summary>
        <dl className="facts ld-more">
          <dt>Commit</dt><dd><code>{e.sha.slice(0, 7)}</code> · {e.commits} {e.commits === 1 ? "commit" : "commits"}</dd>
          <dt>First saved</dt><dd>{day(e.recordedAt)}</dd>
          {e.bot && <><dt>Opened by</dt><dd>{BOT_NAMES[e.bot]}</dd></>}
          {e.mergedBy !== "notApplicable" && <><dt>Merge</dt><dd>{MERGED[e.mergedBy]}</dd></>}
          {(after || e.cancelledAfterMerge) && <><dt>After the merge</dt><dd>{after ? "A check failed on the merged commit" : "Checks on the merged commit were cancelled"}</dd></>}
          <dt>Bot review</dt><dd>{BOTS[e.reviewBots] ?? BOTS.unknown}</dd>
          <dt>Agent signs</dt><dd>{e.agents.length ? e.agents.map((a) => `${AGENT_NAMES[a.agent]} (${a.role}, ${CONFIDENCE[a.confidence as AgentConfidence]?.word.toLowerCase() ?? a.confidence})`).join("; ") : "None seen. This does not show that a person wrote it."}</dd>
          <dt>Files</dt>
          <dd>{e.files === null ? "Not checked" : [e.files.state === "partial" ? "Partly checked" : "", ...flags.map(([k, n]) => `${FLAGS[k] ?? k} (${n} ${n === 1 ? "file" : "files"})`)].filter(Boolean).join("; ") || "No risky files or weakened tests seen"}</dd>
          {e.corrections.length > 0 && <><dt>Corrections</dt><dd><ul>{e.corrections.flatMap((c, i) => correctionLines(c, branch, masked).map((t) => <li key={`${i} ${t}`}>{day(c.at)}: {t}</li>))}</ul></dd></>}
        </dl>
      </details>
    </li>
  );
}

/** Everything recorded, newest first, a page at a time. It needs no network. `read` changes after each reading. */
export function SavedRecord({ p, read, branch, masked }: { p: Project; read: unknown; branch: string | null; masked: boolean }) {
  const [page, setPage] = useState<RecordPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Answers for an earlier reading are dropped.
  const reading = useRef(0);
  const load = (offset: number) => {
    const mine = reading.current;
    setBusy(true); setError(null);
    api.landedRecord(p, offset).then(
      (next) => { if (mine !== reading.current) return; setPage((s) => (offset && s ? addRecordPage(s, next) : next)); setBusy(false); },
      (e) => { if (mine !== reading.current) return; setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  useEffect(() => {
    load(0);
    return () => { reading.current++; };
  }, [p.path, read]);

  return (
    <>
      {error && <p role="alert">⚠ {masked ? "The saved record could not be read." : error}</p>}
      {!page && busy && <p className="muted" role="status">Reading the saved record…</p>}
      {page && <RecordLine status={page.status} />}
      {page && page.entries.length > 0 && (
        <>
          <p className="muted small" role="status">Showing {page.entries.length} of {page.total}, newest first. Older changes stay here after GitHub's list has moved on.</p>
          <ul className="ld-rows panel">
            {page.entries.map((e) => <SavedEntry key={e.kind === "change" ? e.sha : `${e.runId} ${e.approvedAt}`} e={e} branch={branch} masked={masked} />)}
          </ul>
        </>
      )}
      {page?.next != null && <button type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) load(page.next!); }}>Show older entries</button>}
    </>
  );
}

/** "Export audit record": a range of local days, as Markdown or CSV. */
export function ExportRecord({ p, useGh, masked }: { p: Project; useGh: boolean; masked: boolean }) {
  const [open, setOpen] = useState(false);
  const [days, setDays] = useState(() => presetDays("month"));
  const [done, setDone] = useState<AuditExport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const backwards = !!days.from && !!days.to && days.from > days.to;
  const set = (next: { from: string; to: string }) => { setDays(next); setDone(null); setError(null); };
  const preset = (r: RangePreset) => set(presetDays(r));
  const go = (format: "csv" | "markdown") => {
    if (busy || backwards) return;
    setBusy(true); setDone(null); setError(null);
    api.exportAudit(p, format, auditRange(days.from || null, days.to || null), useGh).then(
      (r) => { setDone(r); setBusy(false); },
      (e) => { setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  return (
    <div className="ld-export small">
      <button type="button" className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Close export" : "Export audit record…"}</button>
      {open && (
        <div className="box costbox">
          <p><b>The file is not encrypted.</b> It is written to the app's audit-exports folder, from the saved record, and works offline. It lists what was never read or not checked. For a private, internal or unknown-visibility repository, titles are left out unless "Share this repository's item text" is on (Run tab).</p>
          <div className="ld-range" role="group" aria-label="Range">
            {PRESETS.map(([r, label]) => {
              const d = presetDays(r);
              return <button key={r} type="button" className="act" aria-pressed={d.from === days.from && d.to === days.to} onClick={() => preset(r)}>{label}</button>;
            })}
            <label>From <input type="date" value={days.from} onChange={(e) => set({ ...days, from: e.target.value })} /></label>
            <label>To <input type="date" value={days.to} onChange={(e) => set({ ...days, to: e.target.value })} /></label>
          </div>
          <p className="muted">Both days are included, in this computer's time zone. An empty date leaves that side open.</p>
          {backwards && <p role="alert">⚠ The first day is after the last.</p>}
          <div className="ld-range">
            <button type="button" className="act" aria-disabled={busy || backwards} onClick={() => go("markdown")}>Export Markdown</button>
            <button type="button" className="act" aria-disabled={busy || backwards} onClick={() => go("csv")}>Export CSV</button>
          </div>
          <div role="status">
            {done && <>
              <p>Saved: <code>{done.path}</code></p>
              <p>{done.changes} changes, {done.approvals} run approvals, {done.gaps} noted gaps{done.damaged > 0 && `, ${done.damaged} damaged lines`}.{done.redacted && " Titles were left out."}</p>
            </>}
          </div>
          {error && <p role="alert">⚠ {masked ? "The record could not be exported." : error}</p>}
        </div>
      )}
    </div>
  );
}
