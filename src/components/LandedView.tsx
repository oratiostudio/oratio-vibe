import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { AGENT_NAMES, CONFIDENCE } from "../lib/agents";
import { UNLOCK } from "../lib/board";
import { ago, STATE_META } from "../lib/format";
import { addPage, boundText, filesNote, filesNumber, headline, inFilter, itemsUnread, landedCounts, landedMasked, unreadFor, withFiles, type LandedFilter } from "../lib/landed";
import { FLAGS, type Mark } from "../lib/live";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import type { Landed, LandedAttention, LandedFiles, LandedRow, Project } from "../lib/types";

const CHECKS: Record<LandedRow["checks"], Mark> = {
  passed: { glyph: "✓", word: "Checks passed", tone: "ok" },
  failed: { glyph: "✕", word: "Checks failed", tone: "bad" },
  pending: { glyph: "…", word: "Checks not finished", tone: "warn" },
  cancelled: { glyph: "⚠", word: "Checks were cancelled", tone: "warn" },
  none: { glyph: "⚠", word: "No checks ran", tone: "warn" },
  unknown: { glyph: "?", word: "Checks not checked", tone: "idle" },
};

// A missing review is a plain fact, not a fault: someone working alone has no second reviewer.
const PEOPLE: Record<LandedRow["review"]["people"], Mark> = {
  approved: { glyph: "✓", word: "Approved by someone else", tone: "ok" },
  changesRequested: { glyph: "⚠", word: "Changes were requested", tone: "warn" },
  commented: { glyph: "○", word: "Commented on, not approved", tone: "idle" },
  none: { glyph: "○", word: "No review", tone: "idle" },
  unknown: { glyph: "?", word: "Review not checked", tone: "idle" },
};
const BOTS: Record<LandedRow["review"]["bots"], string> = {
  approved: "A bot approved", changesRequested: "A bot requested changes", commented: "A bot commented",
  none: "No bot review", unknown: "Bot reviews not checked",
};

const ATTENTION: Record<LandedAttention, string> = {
  straight: "No pull request into the default branch", checksFailed: "Checks failed", checksCancelled: "Checks were cancelled", failedAfterMerge: "A check failed on the merged commit",
  noChecks: "No checks ran", riskyFiles: "Risky files or weakened tests",
};
const BOT_NAMES = { dependabot: "Dependabot", renovate: "Renovate", other: "a bot" };
const MERGED = { same: "Merged by the same account that opened it", another: "Merged by another account", unknown: "Who merged it was not checked", notApplicable: "" };

/** The default branch by name, unless the name is hidden or unknown. */
const branchName = (l: Landed, masked: boolean) => (!masked && l.defaultBranch) || "the default branch";

function howText(r: LandedRow, l: Landed, masked: boolean): string {
  const { kind, number, base } = r.how;
  if (kind === "pull") return `Pull request #${number}`;
  if (kind === "direct") return `Straight to ${branchName(l, masked)}`;
  if (kind === "otherBranch") return `Pull request #${number} into ${(!masked && base) || "another branch"}, then on to ${branchName(l, masked)} without one`;
  return "How it landed: not checked";
}

/** A pull request's checks ran before the merge, on its own last commit. */
const checksOf = (r: LandedRow): Mark => (r.how.kind === "pull" && r.checks === "passed" ? { ...CHECKS.passed, word: "Checks passed before merge" } : CHECKS[r.checks]);
const AFTER: Mark = { glyph: "✕", word: "A check failed on the merged commit", tone: "bad" };

const Said = ({ m }: { m: Mark }) => <span data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;

/** Loaded only while the tab is open. Read-only. */
export function LandedView({ p, useGh, hidePrivate, onItem }: { p: Project; useGh: boolean; hidePrivate: boolean; onItem?: (id: string) => void }) {
  const [landed, setLanded] = useState<Landed | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [filter, setFilter] = useState<LandedFilter>("changes");
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [checking, setChecking] = useState<ReadonlySet<string>>(new Set());
  // Answers for an earlier reading are dropped.
  const reading = useRef(0);
  // The same as `checking`, kept current between renders so one row is not asked for twice.
  const asked = useRef(new Set<string>());
  const olderButton = useRef<HTMLButtonElement>(null);
  const againButton = useRef<HTMLButtonElement>(null);

  const read = (from: string | null) => {
    const mine = reading.current;
    setBusy(true); setError(null);
    api.landed(p, useGh, from).then(
      (next) => {
        if (mine !== reading.current) return;
        // the last page takes its button away: keep the keyboard's place on the one beside it
        if (from && next.rows.length && !next.older && document.activeElement === olderButton.current) againButton.current?.focus();
        setLanded((l) => (from && l ? addPage(l, next) : next)); setBusy(false);
      },
      (e) => { if (mine !== reading.current) return; setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  /** Forget what is in flight, and read the newest page. The list shown stays until the answer, unless it is cleared. */
  const restart = (clear: boolean) => {
    reading.current++;
    asked.current = new Set();
    setChecking(new Set()); setOpen(new Set());
    if (clear) setLanded(null);
    read(null);
  };
  // Not on every rescan of the project: a reading asks GitHub, so it is repeated only when asked for.
  useEffect(() => {
    restart(true);
    return () => { reading.current++; };
  }, [p.path, useGh]);

  const toggle = (r: LandedRow) => {
    const next = new Set(open);
    if (!next.delete(r.sha)) next.add(r.sha);
    setOpen(next);
    if (!next.has(r.sha) || r.files.state !== "notChecked" || asked.current.has(r.sha)) return;
    const mine = reading.current;
    asked.current.add(r.sha);
    setChecking(new Set(asked.current));
    const done = (files: LandedFiles) => {
      if (mine !== reading.current) return;
      asked.current.delete(r.sha);
      setChecking(new Set(asked.current));
      setLanded((l) => l && { ...l, rows: l.rows.map((x) => (x.sha === r.sha ? withFiles(x, files) : x)) });
    };
    api.landedFiles(p, useGh, r.sha, filesNumber(r)).then(done, () => done({ state: "notChecked", flags: [], note: "The changed files could not be read" }));
  };

  const masked = landedMasked(hidePrivate, isPrivate(p), landed?.visibility);
  return (
    <div className="ld">
      {error && <p role="alert">⚠ {masked ? "What landed could not be read." : error}</p>}
      <p className="muted" role="status">{busy ? (landed ? "Reading…" : "Reading what landed…") : ""}</p>
      {landed && <LandedList landed={landed} masked={masked} filter={filter} onFilter={setFilter} open={open} checking={checking} onToggle={toggle} onItem={onItem} itemIds={new Set(p.items.map((i) => i.id))} />}
      {/* aria-disabled, not disabled: a disabled button drops the keyboard's focus */}
      {landed?.older && <button ref={olderButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) read(landed.older); }}>Load older changes</button>}
      {(landed || error) && <button ref={againButton} type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) restart(false); }}>Read again</button>}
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
    ["straight", "↓", `straight to ${branchName(landed, masked)}`, n.straight],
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
  const named = r.items.flatMap((i) => (i.rowId ? [i.rowId] : []));
  const unnamed = r.items.length - named.length;
  const ids = [...named, ...(unnamed ? [`${unnamed} linked ${unnamed === 1 ? "item" : "items"} without an id`] : [])].join(", ");
  const panel = `ld-${r.sha}`;
  return (
    <li>
      <button type="button" className="ld-row" aria-expanded={open} aria-controls={open ? panel : undefined} onClick={() => onToggle(r)}>
        <span className="ld-title"><span aria-hidden="true">{open ? "▾" : "▸"}</span> {title}</span>
        <span className="ld-meta">
          {r.attention.length > 0 && <b data-tone={r.attention.includes("checksFailed") || r.failedAfterMerge ? "bad" : "warn"}><span aria-hidden="true">⚠</span> Needs a look: {r.attention.map((a) => ATTENTION[a].toLowerCase()).join(", ")}</b>}
          <span>{r.when === null ? "date unknown" : ago(r.when)}</span>
          <span>{howText(r, landed, masked)}</span>
          <Said m={checksOf(r)} />
          <Said m={PEOPLE[r.review.people]} />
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
        <dd>{howText(r, landed, masked)} · {r.commits} {r.commits === 1 ? "commit" : "commits"} · <code>{r.sha.slice(0, 7)}</code></dd>
        {r.mergedBy !== "notApplicable" && <><dt>Merge</dt><dd>{MERGED[r.mergedBy]}</dd></>}
        <dt>Checks</dt>
        <dd><Said m={checksOf(r)} />{r.failedAfterMerge && <> · <Said m={AFTER} /></>}{r.cancelledAfterMerge && " · Checks on the merged commit were cancelled"}</dd>
        <dt>Review</dt>
        <dd><Said m={PEOPLE[r.review.people]} /> · {BOTS[r.review.bots]}</dd>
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
