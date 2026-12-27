import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { AGENT_NAMES, CONFIDENCE } from "../lib/agents";
import { UNLOCK } from "../lib/board";
import { ago, STATE_META } from "../lib/format";
import { addPage, boundText, filesNote, filesNumber, headline, inFilter, itemsUnread, landedCounts, landedMasked, unreadFor, withFiles, AFTER, ATTENTION, BOT_NAMES, botsText, branchName, checksOf, howText, MERGED, peopleMark, type LandedFilter } from "../lib/landed";
import { FLAGS, type Mark } from "../lib/live";
import { itemsText, withApprovals } from "../lib/record";
import { ExportRecord, HIDDEN_WARNING, onGithub, RecordLine, SavedFirst, SavedRecord } from "./LandedRecord";
import { StatusReport } from "./StatusReport";
import { pages } from "../lib/cache";
import { useLanded } from "../lib/useLanded";
import { Freshness } from "./Freshness";
import { SessionsList } from "./SessionsList";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import type { Landed, LandedRow, LandedRowFiles, Project } from "../lib/types";

export const Said = ({ m }: { m: Mark }) => <span data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;

/** Read when the tab is shown, then kept: see `lib/cache`. Every read saves what it saw to the record. Read-only. */
export function LandedView({ p, useGh, hidePrivate, onItem, active = true, recordedAt }: { p: Project; useGh: boolean; hidePrivate: boolean; onItem?: (id: string) => void; active?: boolean; /** When the app last saved what landed by itself. */ recordedAt?: number | null }) {
  const { key, entry, refresh } = useLanded(p, useGh, active);
  const landed = entry.value ?? null;
  // the older page being read, and why one could not be
  const [older, setOlder] = useState<{ busy: boolean; error?: string }>({ busy: false });
  const busy = entry.busy || older.busy;
  const error = older.error ?? entry.error;
  const [filter, setFilter] = useState<LandedFilter>("changes");
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [view, setView] = useState<"listed" | "saved" | "sessions">("listed");
  // why the changed files of an opened row were not added to the record
  const [unsaved, setUnsaved] = useState<string | null>(null);
  const [checking, setChecking] = useState<ReadonlySet<string>>(new Set());
  // Answers for an earlier reading are dropped.
  const reading = useRef(0);
  // The same as `checking`, kept current between renders so one row is not asked for twice.
  const asked = useRef(new Set<string>());
  const olderButton = useRef<HTMLButtonElement>(null);
  const againButton = useRef<HTMLButtonElement>(null);

  // This view stays mounted, so a run approved or a session started elsewhere on the page reaches the saved record without asking GitHub again.
  const [approved, setApproved] = useState(0);
  useEffect(() => {
    let live = true;
    const reread = () => {
      api.landedRecord(p, 0).then(({ status }) => { if (live) pages.update<Landed>(key, (l) => (l.record ? { ...l, record: withApprovals(l.record, status) } : l)); }, () => {});
    };
    // a run may have been approved while this view was not there
    if (pages.get<Landed>(key)?.value?.record) reread();
    const f = () => { setApproved((n) => n + 1); reread(); };
    window.addEventListener("pe-launched", f);
    return () => { live = false; window.removeEventListener("pe-launched", f); };
  }, [p, key]);

  // the app saved more by itself: the counts and the saved list follow, without asking GitHub
  useEffect(() => {
    if (!recordedAt || !pages.get<Landed>(key)?.value?.record) return;
    let live = true;
    api.landedRecord(p, 0).then(({ status }) => { if (live) pages.update<Landed>(key, (l) => ({ ...l, record: status })); }, () => {});
    return () => { live = false; };
  }, [recordedAt, key]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Forget what is in flight for the list shown. */
  const forget = () => {
    reading.current++;
    asked.current = new Set();
    setChecking(new Set()); setOpen(new Set()); setOlder({ busy: false }); setUnsaved(null);
  };
  useEffect(() => {
    forget();
    return () => { reading.current++; };
  }, [key]);

  const readOlder = (from: string) => {
    const mine = reading.current;
    setOlder({ busy: true });
    api.landed(p, useGh, from).then(
      (next) => {
        if (mine !== reading.current) return;
        // the last page takes its button away: keep the keyboard's place on the one beside it
        if (next.rows.length && !next.older && document.activeElement === olderButton.current) againButton.current?.focus();
        // only under the list it was asked for
        pages.update<Landed>(key, (l) => (l.older === from ? addPage(l, next) : l));
        setOlder({ busy: false });
      },
      (e) => { if (mine === reading.current) setOlder({ busy: false, error: String(e?.message ?? e) }); },
    );
  };

  const toggle = (r: LandedRow) => {
    const next = new Set(open);
    if (!next.delete(r.sha)) next.add(r.sha);
    setOpen(next);
    if (!next.has(r.sha) || r.files.state !== "notChecked" || asked.current.has(r.sha)) return;
    const mine = reading.current;
    asked.current.add(r.sha);
    setChecking(new Set(asked.current));
    const done = ({ recordWarning, ...files }: LandedRowFiles) => {
      if (mine !== reading.current) return;
      if (recordWarning) setUnsaved(recordWarning);
      asked.current.delete(r.sha);
      setChecking(new Set(asked.current));
      pages.update<Landed>(key, (l) => ({ ...l, rows: l.rows.map((x) => (x.sha === r.sha ? withFiles(x, files) : x)) }));
    };
    api.landedFiles(p, useGh, r.sha, filesNumber(r)).then(done, () => done({ state: "notChecked", flags: [], note: "The changed files could not be read" }));
  };

  const masked = landedMasked(hidePrivate, isPrivate(p), landed?.visibility);
  return (
    <div className="ld">
      <div className="ld-views" role="group" aria-label="Which list">
        <button type="button" className="act" aria-pressed={view === "listed"} onClick={() => setView("listed")}>What landed</button>
        <button type="button" className="act" aria-pressed={view === "saved"} onClick={() => setView("saved")}>Saved record</button>
        <button type="button" className="act" aria-pressed={view === "sessions"} onClick={() => setView("sessions")}>Sessions</button>
      </div>
      {error && <p role="alert">⚠ {masked ? "What landed could not be read." : error}</p>}
      {unsaved && <p role="alert">⚠ {masked ? HIDDEN_WARNING : unsaved}</p>}
      <p className="muted" role="status">{entry.busy && !landed ? "Reading what landed…" : older.busy ? "Reading…" : ""}</p>
      <Freshness entry={entry} />
      {landed?.olderKept && <p className="muted small">The older changes you loaded are as they were when loaded; only the newest page is refreshed.</p>}
      {/* siblings: each needs its own key, or React keeps a second copy when the list changes */}
      <div className="ld-exports">
        <StatusReport key={`status ${p.path}`} projects={[p]} useGh={useGh} masked={masked} />
        <ExportRecord key={`export ${p.path}`} p={p} useGh={useGh} masked={masked} />
      </div>
      {view === "listed" && landed?.record && <RecordLine status={landed.record} masked={masked} online={onGithub(p)} />}
      {view === "sessions" ? <SessionsList key={`sessions ${p.path}`} p={p} changed={`${approved} ${recordedAt} ${landed?.record?.changes}`} masked={masked} /> : view === "saved" ? <SavedRecord key={`saved ${p.path}`} p={p} read={landed?.record} approved={approved} branch={landed?.defaultBranch ?? null} masked={masked} /> : <>
        {!landed && <SavedFirst key={p.path} p={p} masked={masked} failed={!entry.busy && !!entry.error} />}
        {landed && <LandedList landed={landed} masked={masked} filter={filter} onFilter={setFilter} open={open} checking={checking} onToggle={toggle} onItem={onItem} itemIds={new Set(p.items.map((i) => i.id))} />}
        {/* aria-disabled, not disabled: a disabled button drops the keyboard's focus */}
        {landed?.older && <button ref={olderButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) readOlder(landed.older!); }}>Load older changes</button>}
        {(landed || error) && <button ref={againButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) { forget(); refresh(); } }}>Read again</button>}
      </>}
    </div>
  );
}

interface ListProps {
  landed: Landed; masked: boolean; filter: LandedFilter; onFilter: (f: LandedFilter) => void;
  open: ReadonlySet<string>; checking?: ReadonlySet<string>; onToggle: (r: LandedRow) => void;
  onItem?: (id: string) => void; itemIds?: ReadonlySet<string>;
}

/** Plain elements only, so it renders in a test. */
export function LandedList({ landed, masked, filter, onFilter, open, checking, onToggle, onItem, itemIds }: ListProps) {
  const { rows, itemsChecked, notes } = landed;
  const n = landedCounts(rows, itemsChecked);
  // the chosen count can stop existing, as when a later reading has no work items
  const chosen = filter === "noItem" && !itemsChecked ? "changes" : filter;
  const shown = rows.filter((r) => inFilter(r, chosen, itemsChecked));
  const files = filesNote(landed);
  const tiles: [LandedFilter, string, string, number | null][] = [
    ["changes", "≡", rows.length === 1 ? "change" : "changes", n.changes],
    ["straight", "↓", `straight to ${branchName(landed.defaultBranch, masked)}`, n.straight],
    ["checks", "✕", "failed or missing checks", n.checks],
    ["noReview", "○", "no review", n.noReview],
    ["noItem", "∅", "no linked item", n.noItem],
  ];
  return (
    <>
      <div className="ld-head">
        <div role="status"><h2>{headline(landed)}</h2></div>
        <span className="muted small">{boundText(landed)}</span>
      </div>
      {notes.map((t) => <p key={t} className="muted small">⚠ {t}</p>)}
      {rows.length > 0 && (
        <div className="ld-strip" role="group" aria-label="Show only">
          {tiles.map(([f, glyph, word, count]) => {
            if (count === null) return null;
            const unread = unreadFor(rows, f);
            return (
              <button key={f} type="button" className="stat" aria-pressed={chosen === f} onClick={() => onFilter(chosen === f ? "changes" : f)}>
                <b>{count === 0 && unread > 0 ? "?" : count}</b>
                <span><span aria-hidden="true">{glyph}</span> {word}{unread > 0 && ` · ${unread} not checked`}</span>
              </button>
            );
          })}
        </div>
      )}
      {!itemsChecked && rows.length > 0 && <p className="muted small">This project has no work items to match, so linked items are not counted.</p>}
      {files && <p className="muted small">{files}</p>}
      {landed.olderNotes?.map((t) => <p key={t} className="muted small" role="status">⚠ Older changes: {t}</p>)}
      {rows.length > 0 && shown.length === 0 && <p className="muted">None found among the changes listed{unreadFor(rows, chosen) > 0 ? ", but some could not be checked" : ""}.</p>}
      {shown.length > 0 && (
        <ul className="ld-rows panel">
          {shown.map((r) => <Row key={r.sha} r={r} landed={landed} masked={masked} open={open.has(r.sha)} checking={!!checking?.has(r.sha)} onToggle={onToggle} onItem={onItem} itemIds={itemIds} />)}
        </ul>
      )}
    </>
  );
}

function Row({ r, landed, masked, open, checking, onToggle, onItem, itemIds }: { r: LandedRow; landed: Landed; masked: boolean; open: boolean; checking: boolean; onToggle: (r: LandedRow) => void } & Pick<ListProps, "onItem" | "itemIds">) {
  const title = masked ? HIDDEN_TEXT : r.title || "(no title)";
  const agents = [...new Set(r.agents.map((a) => AGENT_NAMES[a.agent]))].join(", ");
  // "#" stands for a row without an id, as in the saved record
  const ids = itemsText(r.items.map((i) => i.rowId ?? "#"));
  const panel = `ld-${r.sha}`;
  return (
    <li>
      <button type="button" className="ld-row" aria-expanded={open} aria-controls={open ? panel : undefined} onClick={() => onToggle(r)}>
        <span className="ld-title"><span aria-hidden="true">{open ? "▾" : "▸"}</span> {title}</span>
        <span className="ld-meta">
          {r.attention.length > 0 && <b data-tone={r.attention.includes("checksFailed") || r.failedAfterMerge ? "bad" : "warn"}><span aria-hidden="true">⚠</span> Needs a look: {r.attention.map((a) => ATTENTION[a].toLowerCase()).join(", ")}</b>}
          <span>{r.when === null ? "date unknown" : ago(r.when)}</span>
          <span>{howText(r.how, landed.defaultBranch, masked)}</span>
          <Said m={checksOf(r.how.kind, r.checks)} />
          <Said m={peopleMark(r.review)} />
          {agents && <span><span aria-hidden="true">🤖</span> {agents}</span>}
          {r.bot && <span>Opened by {BOT_NAMES[r.bot]}</span>}
          {ids ? <span>{ids}</span> : landed.itemsChecked && <span>{itemsUnread(r) ? "Linked items not checked" : "No linked item"}</span>}
        </span>
      </button>
      {open && <Details id={panel} checking={checking} r={r} landed={landed} masked={masked} onItem={onItem} itemIds={itemIds} />}
    </li>
  );
}

function Details({ id, checking, r, landed, masked, onItem, itemIds }: { id: string; checking: boolean; r: LandedRow; landed: Landed; masked: boolean } & Pick<ListProps, "onItem" | "itemIds">) {
  const { state, flags, note } = r.files;
  const url = r.url;
  return (
    <div className="ld-more" id={id}>
      <dl className="facts">
        <dt>How it landed</dt>
        <dd>{howText(r.how, landed.defaultBranch, masked)} · {r.commits} {r.commits === 1 ? "commit" : "commits"} · <code>{r.sha.slice(0, 7)}</code></dd>
        {r.mergedBy !== "notApplicable" && <><dt>Merge</dt><dd>{MERGED[r.mergedBy]}</dd></>}
        <dt>Checks</dt>
        <dd><Said m={checksOf(r.how.kind, r.checks)} />{r.failedAfterMerge && <> · <Said m={AFTER} /></>}{r.cancelledAfterMerge && " · Checks on the merged commit were cancelled"}</dd>
        <dt>Review</dt>
        <dd><Said m={peopleMark(r.review)} /> · {botsText(r.review)}</dd>
        <dt>Agent signs</dt>
        <dd>{r.agents.length ? r.agents.map((a) => `${AGENT_NAMES[a.agent]} (${a.role}, ${CONFIDENCE[a.confidence].word.toLowerCase()})`).join("; ") : "None seen. This does not show that a person wrote it."}</dd>
        <dt>Work items</dt>
        <dd>
          {!landed.itemsChecked ? "No work items to match" : r.items.length === 0 ? (itemsUnread(r) ? "Not checked" : "No linked item") : (
            <ul>
              {r.items.map((i) => {
                const text = masked ? (i.rowId ? `${i.rowId} — ${HIDDEN_TEXT}` : HIDDEN_TEXT) : i.text;
                return (
                  <li key={i.itemId}>
                    {onItem && itemIds?.has(i.itemId) ? <button type="button" className="linkbtn" onClick={() => onItem(i.itemId)}>{text}</button> : text}
                    {" "}<span className="muted">({STATE_META[i.state].label}; matched by {i.by === "id" ? "its id" : "the pull request it cites"})</span>
                  </li>
                );
              })}
            </ul>
          )}
        </dd>
        <dt>Files</dt>
        <dd><div role="status">
          {checking ? "Checking files…" : <>
          {state === "checked" && flags.length === 0 && <Said m={{ glyph: "✓", word: "No risky files or weakened tests seen", tone: "ok" }} />}
          {state !== "checked" && <Said m={{ glyph: "?", word: `${state === "partial" ? "Partly checked" : "Not checked"}${note ? `: ${note}` : ""}`, tone: "idle" }} />}
          {flags.length > 0 && (
            <ul>
              {flags.map((f, i) => <li key={i}><span data-tone="warn"><span aria-hidden="true">⚠</span> {FLAGS[f.kind]}</span>{!masked && <> <code>{f.path}</code></>}</li>)}
            </ul>
          )}
          </>}
        </div></dd>
      </dl>
      {url && (masked
        ? <p className="muted">🔒 {UNLOCK} to open it on GitHub.</p>
        : <button type="button" className="linkbtn" onClick={() => void api.openUrl(url)}>Open on GitHub</button>)}
    </div>
  );
}
