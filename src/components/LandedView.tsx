import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { AGENT_NAMES, CONFIDENCE } from "../lib/agents";
import { UNLOCK } from "../lib/board";
import { ago, STATE_META } from "../lib/format";
import { addPage, boundText, headline, inFilter, landedCounts, landedMasked, unreadFor, withFiles, type LandedFilter } from "../lib/landed";
import { FLAGS } from "../lib/live";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import type { Landed, LandedAttention, LandedRow, Project } from "../lib/types";

type Tone = "ok" | "warn" | "bad" | "idle";
type Mark = { glyph: string; word: string; tone: Tone };

const CHECKS: Record<LandedRow["checks"], Mark> = {
  passed: { glyph: "✓", word: "Checks passed", tone: "ok" },
  failed: { glyph: "✕", word: "Checks failed", tone: "bad" },
  pending: { glyph: "…", word: "Checks not finished", tone: "warn" },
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
  straight: "No pull request", checksFailed: "Checks failed", noChecks: "No checks ran", riskyFiles: "Risky files or weakened tests",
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

const Said = ({ m }: { m: Mark }) => <span data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;

/** Loaded only while the tab is open. Read-only. */
export function LandedView({ p, useGh, hidePrivate, onItem }: { p: Project; useGh: boolean; hidePrivate: boolean; onItem?: (id: string) => void }) {
  const [landed, setLanded] = useState<Landed | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [filter, setFilter] = useState<LandedFilter>("changes");
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [round, setRound] = useState(0);
  // Answers for an earlier reading are dropped.
  const reading = useRef(0);
  const checking = useRef(new Set<string>());

  const read = (from: string | null) => {
    const mine = reading.current;
    setBusy(true); setError(null);
    api.landed(p, useGh, from).then(
      (next) => { if (mine !== reading.current) return; setLanded((l) => (from && l ? addPage(l, next) : next)); setBusy(false); },
      (e) => { if (mine !== reading.current) return; setError(String(e?.message ?? e)); setBusy(false); },
    );
  };
  // Not on every rescan of the project: a reading asks GitHub, so it is repeated only when asked for.
  useEffect(() => {
    reading.current++;
    checking.current = new Set();
    setLanded(null); setOpen(new Set());
    read(null);
    return () => { reading.current++; };
  }, [p.path, useGh, round]);

  const toggle = (r: LandedRow) => {
    const next = new Set(open);
    if (!next.delete(r.sha)) next.add(r.sha);
    setOpen(next);
    if (!next.has(r.sha) || r.files.state !== "notChecked" || checking.current.has(r.sha)) return;
    const mine = reading.current;
    checking.current.add(r.sha);
    const done = () => { if (mine === reading.current) checking.current.delete(r.sha); };
    api.landedFiles(p, useGh, r.sha, r.how.kind === "pull" ? r.how.number : null).then(
      (files) => { done(); if (mine === reading.current) setLanded((l) => l && { ...l, rows: l.rows.map((x) => (x.sha === r.sha ? withFiles(x, files) : x)) }); },
      () => { done(); if (mine === reading.current) setLanded((l) => l && { ...l, rows: l.rows.map((x) => (x.sha === r.sha ? withFiles(x, { state: "notChecked", flags: [], note: "The changed files could not be read" }) : x)) }); },
    );
  };

  const masked = landedMasked(hidePrivate, isPrivate(p), landed?.visibility);
  return (
    <div className="ld">
      {error && <p role="alert">⚠ {masked ? "What landed could not be read." : error}</p>}
      {!landed && !error && <p className="muted" role="status">Reading what landed…</p>}
      {landed && <LandedList landed={landed} masked={masked} filter={filter} onFilter={setFilter} open={open} onToggle={toggle} onItem={onItem} itemIds={new Set(p.items.map((i) => i.id))} />}
      {landed?.older && <button type="button" className="act" disabled={busy} onClick={() => read(landed.older)}>{busy ? "Reading…" : "Load older changes"}</button>}
      {(landed || error) && <button type="button" className="act" disabled={busy} onClick={() => setRound((n) => n + 1)}>Read again</button>}
    </div>
  );
}

interface ListProps {
  landed: Landed; masked: boolean; filter: LandedFilter; onFilter: (f: LandedFilter) => void;
  open: ReadonlySet<string>; onToggle: (r: LandedRow) => void;
  onItem?: (id: string) => void; itemIds?: ReadonlySet<string>;
}

/** Plain elements only, so it renders in a test. */
export function LandedList({ landed, masked, filter, onFilter, open, onToggle, onItem, itemIds }: ListProps) {
  const { rows, itemsChecked, notes } = landed;
  const n = landedCounts(rows, itemsChecked);
  // the chosen count can stop existing, as when a later reading has no work items
  const chosen = filter === "noItem" && !itemsChecked ? "changes" : filter;
  const shown = rows.filter((r) => inFilter(r, chosen, itemsChecked));
  const unchecked = rows.filter((r) => r.files.state !== "checked").length;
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
      {unchecked > 0 && <p className="muted small">Files are not fully checked for {unchecked} of {rows.length}. Open a row to check them.</p>}
      {rows.length > 0 && shown.length === 0 && <p className="muted">None found among the changes listed{unreadFor(rows, chosen) > 0 ? ", but some could not be checked" : ""}.</p>}
      {shown.length > 0 && (
        <ul className="ld-rows panel">
          {shown.map((r) => <Row key={r.sha} r={r} landed={landed} masked={masked} open={open.has(r.sha)} onToggle={onToggle} onItem={onItem} itemIds={itemIds} />)}
        </ul>
      )}
    </>
  );
}

function Row({ r, landed, masked, open, onToggle, onItem, itemIds }: { r: LandedRow; landed: Landed; masked: boolean; open: boolean; onToggle: (r: LandedRow) => void } & Pick<ListProps, "onItem" | "itemIds">) {
  const title = masked ? HIDDEN_TEXT : r.title || "(no title)";
  const agents = [...new Set(r.agents.map((a) => AGENT_NAMES[a.agent]))].join(", ");
  const ids = r.items.flatMap((i) => (i.rowId ? [i.rowId] : [])).join(", ");
  const panel = `ld-${r.sha}`;
  return (
    <li>
      <button type="button" className="ld-row" aria-expanded={open} aria-controls={open ? panel : undefined} onClick={() => onToggle(r)}>
        <span className="ld-title"><span aria-hidden="true">{open ? "▾" : "▸"}</span> {title}</span>
        <span className="ld-meta">
          {r.attention.length > 0 && <b data-tone={r.attention.includes("checksFailed") ? "bad" : "warn"}><span aria-hidden="true">⚠</span> Needs a look: {r.attention.map((a) => ATTENTION[a].toLowerCase()).join(", ")}</b>}
          <span>{r.when === null ? "date unknown" : ago(r.when)}</span>
          <span>{howText(r, landed, masked)}</span>
          <Said m={CHECKS[r.checks]} />
          <Said m={PEOPLE[r.review.people]} />
          {agents && <span><span aria-hidden="true">🤖</span> {agents}</span>}
          {r.bot && <span>Opened by {BOT_NAMES[r.bot]}</span>}
          {ids ? <span>{ids}</span> : landed.itemsChecked && r.items.length === 0 && <span>No linked item</span>}
        </span>
      </button>
      {open && <Details id={panel} r={r} landed={landed} masked={masked} onItem={onItem} itemIds={itemIds} />}
    </li>
  );
}

function Details({ id, r, landed, masked, onItem, itemIds }: { id: string; r: LandedRow; landed: Landed; masked: boolean } & Pick<ListProps, "onItem" | "itemIds">) {
  const { state, flags, note } = r.files;
  const url = r.url;
  return (
    <div className="ld-more" id={id}>
      <dl className="facts">
        <dt>How it landed</dt>
        <dd>{howText(r, landed, masked)} · {r.commits} {r.commits === 1 ? "commit" : "commits"} · <code>{r.sha.slice(0, 7)}</code></dd>
        {r.mergedBy !== "notApplicable" && <><dt>Merge</dt><dd>{MERGED[r.mergedBy]}</dd></>}
        <dt>Checks</dt>
        <dd><Said m={CHECKS[r.checks]} /></dd>
        <dt>Review</dt>
        <dd><Said m={PEOPLE[r.review.people]} /> · {BOTS[r.review.bots]}</dd>
        <dt>Agent signs</dt>
        <dd>{r.agents.length ? r.agents.map((a) => `${AGENT_NAMES[a.agent]} (${a.role}, ${CONFIDENCE[a.confidence].word.toLowerCase()})`).join("; ") : "None seen. This does not show that a person wrote it."}</dd>
        <dt>Work items</dt>
        <dd>
          {!landed.itemsChecked ? "No work items to match" : r.items.length === 0 ? "No linked item" : (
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
        <dd>
          {state === "checked" && flags.length === 0 && <Said m={{ glyph: "✓", word: "No risky files or weakened tests seen", tone: "ok" }} />}
          {state !== "checked" && <Said m={{ glyph: "?", word: `${state === "partial" ? "Partly checked" : "Not checked"}${note ? `: ${note}` : ""}`, tone: "idle" }} />}
          {flags.length > 0 && (
            <ul>
              {flags.map((f, i) => <li key={i}><span data-tone="warn"><span aria-hidden="true">⚠</span> {FLAGS[f.kind]}</span>{!masked && <> <code>{f.path}</code></>}</li>)}
            </ul>
          )}
        </dd>
      </dl>
      {url && (masked
        ? <p className="muted">🔒 {UNLOCK} to open it on GitHub.</p>
        : <button type="button" className="linkbtn" onClick={() => void api.openUrl(url)}>Open on GitHub</button>)}
    </div>
  );
}
