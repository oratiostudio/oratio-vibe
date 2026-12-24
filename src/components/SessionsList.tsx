import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { ago } from "../lib/format";
import { addSessions, FROM_WORD, readSessions, resultText, strangersText, tiedText } from "../lib/launches";
import { HIDDEN_TEXT } from "../lib/org";
import { itemsText, localDay, problemTexts } from "../lib/record";
import type { LaunchPage, LaunchedSession, Project } from "../lib/types";
import { HIDDEN_WARNING } from "./LandedRecord";

/** One session started from the app, and what came out of it. Plain elements only, so it renders in a test. */
export function SessionRow({ s, masked }: { s: LaunchedSession; masked: boolean }) {
  const at = new Date(s.at);
  const failed = s.result === "failed";
  const named = s.changes.filter((c) => c.named).length;
  const guessed = s.changes.length - named;
  const items = itemsText(s.items);
  return (
    <li>
      <details>
        <summary className="ld-row">
          <span className="ld-title">{FROM_WORD[s.from] ?? "Session"}{items && `: ${items}`}</span>
          <span className="ld-meta">
            <span data-tone={failed ? "bad" : undefined}>{failed && <span aria-hidden="true">✕ </span>}{resultText(s)}</span>
            <span>{ago(at.getTime() / 1000)}</span>
            {named > 0 && <span><span aria-hidden="true">✓</span> {named} landed</span>}
            {guessed > 0 && <span><span aria-hidden="true">?</span> {guessed} inferred</span>}
            {!s.changes.length && !failed && <span>Nothing landed that names it</span>}
          </span>
        </summary>
        <dl className="facts ld-more">
          <dt>Started</dt><dd>{localDay(at)}, {at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</dd>
          <dt>From</dt><dd>{s.baseCommit ? <code>{s.baseCommit.slice(0, 7)}</code> : "Commit not known"}{s.branch && <> on {masked ? "a private branch" : <code>{s.branch}</code>}</>}</dd>
          {s.runId && <><dt>Approved run</dt><dd>{masked ? "Its id is hidden" : <code>{s.runId}</code>}</dd></>}
          {s.sessionId && <><dt>Claude session</dt><dd><code>{s.sessionId}</code></dd></>}
          <dt>Line asked for</dt><dd><code>Oratio-Run: {s.id}</code></dd>
          <dt>Changes</dt>
          <dd>{s.changes.length === 0 ? "None that landed names it" : (
            <ul>{s.changes.map((c) => <li key={c.sha}>{masked ? HIDDEN_TEXT : c.title || "(no title)"} · {c.number === null ? <code>{c.sha.slice(0, 7)}</code> : `#${c.number}`} · {tiedText(c)}</li>)}</ul>
          )}</dd>
        </dl>
      </details>
    </li>
  );
}

/** Every session started from the app, from this computer's record. `changed` follows each launch and each reading. */
export function SessionsList({ p, changed, masked }: { p: Project; changed: unknown; masked: boolean }) {
  const [page, setPage] = useState<LaunchPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const reading = useRef(0);
  const count = useRef<HTMLParagraphElement>(null);
  const olderButton = useRef<HTMLButtonElement>(null);
  const last = useRef(page);
  last.current = page;
  const read = (offset: number, onto: LaunchPage | null) => {
    const mine = ++reading.current;
    setBusy(true); setError(null);
    (onto ? api.launches(p, offset) : readSessions((from) => api.launches(p, from), last.current)).then(
      (next) => {
        if (mine !== reading.current) return;
        // the last page takes its button away: keep the keyboard's place on the count above the list
        if (next.next === null && document.activeElement === olderButton.current) count.current?.focus();
        setPage(onto ? addSessions(onto, next) : next); setBusy(false);
      },
      (e) => { if (mine === reading.current) { setError(String(e?.message ?? e)); setBusy(false); } },
    );
  };
  useEffect(() => {
    read(0, null);
    return () => { reading.current++; };
  }, [p.path, changed]); // eslint-disable-line react-hooks/exhaustive-deps

  const status = page && (masked && page.status.warning ? { ...page.status, warning: HIDDEN_WARNING } : page.status);
  const strangers = page && strangersText(page.strangers);
  return (
    <>
      <p className="muted small">Sessions you started with this app's buttons, from this computer's record. Each is asked to put its line in its pull request. A session can leave the line out and anyone can type it, so it shows where a change came from and proves nothing. Sessions started elsewhere, and the lead runner's jobs, are not listed.</p>
      {error && <p role="alert">⚠ {masked ? "The sessions could not be read." : error}</p>}
      {status && problemTexts(status).map((t) => <p key={t} role="status">⚠ {t}</p>)}
      {!page && busy && <p className="muted" role="status">Reading the sessions…</p>}
      {strangers && <p className="muted small">{strangers}</p>}
      {page && !page.total && !status?.warning && <p className="muted">No session was started from the app since it began to record them. Start one with the "Open in" or "Plan next" buttons, or from Hand to agent.</p>}
      {page && page.sessions.length > 0 && (
        <>
          <p ref={count} tabIndex={-1} className="muted small" role="status">Showing {page.sessions.length} of {page.total}, newest first.</p>
          <ul className="ld-rows panel">{page.sessions.map((s) => <SessionRow key={s.id} s={s} masked={masked} />)}</ul>
        </>
      )}
      {page?.next != null && <button ref={olderButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) read(page.next!, page); }}>Show older sessions</button>}
    </>
  );
}
