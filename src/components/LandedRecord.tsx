import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { AGENT_NAMES, CONFIDENCE } from "../lib/agents";
import { ATTENTION, BOT_NAMES, BOTS, checksOf, howText, MERGED, PEOPLE } from "../lib/landed";
import { FLAGS } from "../lib/live";
import { HIDDEN_TEXT } from "../lib/org";
import { addRecordPage, auditRange, correctionLines, daysOf, itemsText, limitsText, localDay, presetDays, PRESETS, problemTexts, rangeText, readRecord, savedText, type RangeChoice, type RecordEntry } from "../lib/record";
import type { AgentConfidence, AuditExport, Project, PullFlagKind, RecordPage, RecordStatus } from "../lib/types";
import { SPOT_WORD } from "../lib/spot";
import { Said } from "./LandedView";
import { SpotHistory } from "./SpotHistory";

/** Whether what lands is saved by itself while GitHub PRs is on: the app watches the checkouts it found. */
export const onGithub = (p: Pick<Project, "remote" | "remoteOnly">) => !p.remoteOnly && /^(https:\/\/|git@|ssh:\/\/git@)github\.com[/:]/i.test(p.remote ?? "");

/** What is saved, where, and what could not be read. */
export function RecordLine({ status, masked, online = false }: { status: RecordStatus; masked: boolean; /** The project is on GitHub. */ online?: boolean }) {
  return (
    <div className="ld-record small">
      <p>{savedText(status, online)}</p>
      {/* a warning can name a folder on this computer, which carries the repository's name */}
      {problemTexts(masked && status.warning ? { ...status, warning: HIDDEN_WARNING } : status).map((t) => <p key={t} role="status">⚠ {t}</p>)}
      <details>
        <summary>About the saved record</summary>
        {status.file && (masked ? <p>The file is in the record folder of the app's data folder. Its path is hidden.</p> : <p>The file: <code>{status.file}</code></p>)}
        <p>It keeps titles, pull request numbers, commit ids, checks, reviews, linked item ids, agent signs, run approvals, sessions started from the app, your answers about the project and why you set something aside, your spot checks with their notes, and which items you changed or added here (file, line, id and what was set, not the text). Of a session it keeps the tool, the commit and branch, and a hash of the prompt. It keeps no prompts, descriptions, file contents, money or account names.</p>
        <p>It is one computer's copy and is not tamper-proof: anyone who can use this computer account can edit it.</p>
        <p>The app never deletes it, and "Delete every cost record" leaves it alone. To delete it, close the app and delete that file, and the .lock file beside it, by hand. Run approvals are copied into a new record from the run records in the runs folder, so delete those too if they should not come back. Exported audit records are separate files in the audit-exports folder.</p>
        <DeleteSavedAnswers />
      </details>
    </div>
  );
}

/** The answers kept on disk to spare asking GitHub again. They are not the record. */
function DeleteSavedAnswers() {
  const [said, setSaid] = useState("");
  return (
    <>
      <p>Apart from the record, the app saves what it read about pull request commits and merged files, which cannot change, so it need not ask GitHub again: commit ids and times, agent signs and flagged file paths, in the github-answers folder of the app's data folder. It is not part of the record.</p>
      <button type="button" className="act" onClick={() => api.deleteSavedAnswers().then(() => setSaid("Deleted."), () => setSaid("The saved answers could not be deleted."))}>Delete saved GitHub answers</button>
      <p role="status">{said}</p>
    </>
  );
}

/** While the live list is read the first time, what this computer already saved, said to be from earlier. */
export function SavedFirst({ p, masked, failed }: { p: Project; masked: boolean; failed: boolean }) {
  const [page, setPage] = useState<RecordPage | null>(null);
  useEffect(() => {
    let live = true;
    api.landedRecord(p, 0).then((r) => { if (live) setPage(r); }, () => {});
    return () => { live = false; };
  }, [p.path]);
  if (!page?.entries.length) return null;
  return (
    <>
      <p className="muted"><b>Saved earlier</b>, from this computer's record. {failed ? "The live list could not be read." : "The live list is being read."}</p>
      <ul className="ld-rows panel">
        {page.entries.map((e) => <SavedEntry key={e.kind === "change" ? e.sha : `${e.runId} ${e.approvedAt}`} e={e} branch={null} masked={masked} />)}
      </ul>
    </>
  );
}

export const HIDDEN_WARNING = "Something could not be saved or read. The reason is hidden.";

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
  const spot = e.verdicts?.at(-1);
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
            {spot && <span>{SPOT_WORD[spot.verdict]}</span>}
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
          {!!e.runs?.length && <><dt>Session</dt><dd>Its pull request names {e.runs.map((r, i) => <span key={r}>{i > 0 && ", "}<code>{r}</code></span>)}. See Sessions.</dd></>}
          <dt>Files</dt>
          <dd>{e.files === null ? "Not checked" : [e.files.state === "partial" ? "Partly checked" : "", ...flags.map(([k, n]) => `${FLAGS[k] ?? k} (${n} ${n === 1 ? "file" : "files"})`)].filter(Boolean).join("; ") || "No risky files or weakened tests seen"}</dd>
          {!!e.verdicts?.length && <><dt>Spot checks</dt><dd><SpotHistory sha={e.sha} verdicts={e.verdicts} masked={masked} /></dd></>}
          {e.corrections.length > 0 && <><dt>Corrections</dt><dd><ul>{e.corrections.flatMap((c, i) => correctionLines(c, branch, masked).map((t) => <li key={`${i} ${t}`}>{day(c.at)}: {t}</li>))}</ul></dd></>}
        </dl>
      </details>
    </li>
  );
}

/** Everything recorded, newest first, a page at a time. It needs no network. `read` changes after each reading, and
 *  `approved` after each run approval. */
export function SavedRecord({ p, read, approved, branch, masked }: { p: Project; read: unknown; approved?: number; branch: string | null; masked: boolean }) {
  const [page, setPage] = useState<RecordPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Answers for an earlier reading are dropped.
  const reading = useRef(0);
  const count = useRef<HTMLParagraphElement>(null);
  const olderButton = useRef<HTMLButtonElement>(null);
  const run = (answer: Promise<RecordPage>) => {
    const mine = reading.current;
    setBusy(true); setError(null);
    answer.then(
      (next) => {
        if (mine !== reading.current) return;
        // the last page takes its button away: keep the keyboard's place on the count above the list
        if (next.next === null && document.activeElement === olderButton.current) count.current?.focus();
        setPage(next); setBusy(false);
      },
      (e) => { if (mine !== reading.current) return; setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  const fetchPage = (offset: number) => api.landedRecord(p, offset);
  const older = (shown: RecordPage) => run(fetchPage(shown.next!).then((next) => addRecordPage(shown, next)));
  useEffect(() => {
    run(readRecord(fetchPage, page));
    return () => { reading.current++; };
  }, [p.path, read, approved]);

  return (
    <>
      {error && <p role="alert">⚠ {masked ? "The saved record could not be read." : error}</p>}
      {!page && busy && <p className="muted" role="status">Reading the saved record…</p>}
      {page && <RecordLine status={page.status} masked={masked} online={onGithub(p)} />}
      {page && page.entries.length > 0 && (
        <>
          <p ref={count} tabIndex={-1} className="muted small" role="status">Showing {page.entries.length} of {page.total}, newest first. Older changes stay here after GitHub's list has moved on.</p>
          <ul className="ld-rows panel">
            {page.entries.map((e) => <SavedEntry key={e.kind === "change" ? e.sha : `${e.runId} ${e.approvedAt}`} e={e} branch={branch} masked={masked} />)}
          </ul>
        </>
      )}
      {page?.next != null && <button ref={olderButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) older(page); }}>Show older entries</button>}
    </>
  );
}

/** The presets and the two dates of an export. */
export function RangeFields({ days, onPick }: { days: { from: string; to: string }; onPick: (c: RangeChoice) => void }) {
  return (
    <>
        <div className="ld-range" role="group" aria-label="Range">
          {PRESETS.map(([r, label]) => {
            const d = presetDays(r);
            return <button key={r} type="button" className="act" aria-pressed={d.from === days.from && d.to === days.to} onClick={() => onPick(r)}>{label}</button>;
          })}
          <label>From <input type="date" value={days.from} onChange={(e) => onPick({ ...days, from: e.target.value })} /></label>
          <label>To <input type="date" value={days.to} onChange={(e) => onPick({ ...days, to: e.target.value })} /></label>
        </div>
        <p className="muted">Both days are included, in this computer's time zone. An empty date leaves that side open.</p>
    </>
  );
}

/** "Export audit record": a range of local days, as Markdown or CSV. */
export function ExportRecord({ p, useGh, masked }: { p: Project; useGh: boolean; masked: boolean }) {
  const [open, setOpen] = useState(false);
  const [choice, setChoice] = useState<RangeChoice>("month");
  const days = daysOf(choice);
  const [done, setDone] = useState<(AuditExport & { range: string }) | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const backwards = !!days.from && !!days.to && days.from > days.to;
  const set = (next: RangeChoice) => { setChoice(next); setDone(null); setError(null); };
  const go = (format: "csv" | "markdown") => {
    if (busy || backwards) return;
    setBusy(true); setDone(null); setError(null);
    const asked = daysOf(choice);
    api.exportAudit(p, format, auditRange(asked.from || null, asked.to || null), useGh).then(
      (r) => { setDone({ ...r, range: rangeText(asked) }); setBusy(false); },
      (e) => { setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  return (
    <div className="ld-export small">
      <button type="button" className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Close export" : "Export audit record…"}</button>
      {open && (
        <div className="box costbox">
          <p><b>The file is not encrypted.</b> It is written to the app's audit-exports folder, from the saved record, and works offline. It lists what was never read or not checked. For a private, internal or unknown-visibility repository, titles and your answers in words are left out unless "Share this repository's item text" is on (Plan, then Hand to agent).</p>
          <RangeFields days={days} onPick={set} />
          {backwards && <p role="alert">⚠ The first day is after the last.</p>}
          <div className="ld-range">
            <button type="button" className="act" aria-disabled={busy || backwards} onClick={() => go("markdown")}>Export Markdown</button>
            <button type="button" className="act" aria-disabled={busy || backwards} onClick={() => go("csv")}>Export CSV</button>
          </div>
          <div role="status">
            {done && <>
              <p>{masked ? "Saved in the audit-exports folder of the app's data folder. The path is hidden." : <>Saved: <code>{done.path}</code></>}</p>
              <p>Range: {done.range}. {done.changes} changes, {done.approvals} run approvals, {done.gaps} noted gaps{done.damaged > 0 && `, ${done.damaged} damaged lines`}.{done.redacted && " Titles and your answers in words were left out."}</p>
            </>}
          </div>
          {error && <p role="alert">⚠ {masked ? "The record could not be exported." : error}</p>}
        </div>
      )}
    </div>
  );
}
