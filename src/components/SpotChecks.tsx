import { Button, Select } from "@primer/react";
import { useEffect, useId, useRef, useState } from "react";
import { api } from "../lib/api";
import { UNLOCK } from "../lib/board";
import { pages } from "../lib/cache";
import { ago } from "../lib/format";
import { checksOf, howText, landedMasked, withFiles } from "../lib/landed";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import { localDay, problemTexts } from "../lib/record";
import { againText, BACK_DAYS, canGoBack, emptyText, flagText, groups, itemOf, MAX_NOTE, noteTooLong, ratesWith, rateText, SPOT_WORD, spotHeadline, spotSummary, unknownText, unreadText } from "../lib/spot";
import type { Item, Landed, Project, SpotPick, SpotReview } from "../lib/types";
import { useLanded } from "../lib/useLanded";
import { Freshness } from "./Freshness";
import { HIDDEN_WARNING } from "./LandedRecord";
import { Said } from "./LandedView";
import { SpotHistory } from "./SpotHistory";

type Decide = (pick: SpotPick, verdict: "pass" | "fail") => void;

/** Which landed changes a person should look at, and what they said. Nothing is posted to GitHub. */
export function SpotChecks({ p, useGh, hidePrivate, active, onItem, onLanded }: { p: Project; useGh: boolean; hidePrivate: boolean; active: boolean; onItem: (id: string) => void; onLanded: () => void }) {
  const [review, setReview] = useState<SpotReview | null>(null);
  // why the last thing asked for did not work, and why the list could not be read
  const [error, setError] = useState<string | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  const [said, setSaid] = useState("");
  const [busy, setBusy] = useState(false);
  // leaving the project stops a run through many changes
  const here = useRef(true);
  useEffect(() => { here.current = true; return () => { here.current = false; }; }, []);
  const [notes, setNotes] = useState<Record<string, string>>({});
  // while they are off nothing is asked of GitHub
  const { key, entry, refresh } = useLanded(p, useGh, active && !!review?.on);
  const landed = entry.value;
  const warning = review?.on ? landed?.record?.warning : null;
  const masked = landedMasked(hidePrivate, isPrivate(p), landed?.visibility);
  const head = useRef<HTMLHeadingElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const alert = useRef<HTMLParagraphElement>(null);
  // counts what was saved here: a list read before that is older than the answer to it
  const [saves, setSaves] = useState(0);
  // where the keyboard goes once the saved answer is drawn: the change now in that place of the list, or the heading
  const place = useRef<number | null>(null);
  // the change whose files were just read: shown open again wherever it is listed now
  const look = useRef<string | null>(null);

  // read again when Landed was, here or in its own view, since each reading adds to the record
  useEffect(() => {
    if (!active) return;
    let live = true;
    api.spotChecks(p).then(
      (r) => { if (live) { setReview(r); setUnread(null); } },
      (e) => { if (live) setUnread(String(e?.message ?? e)); },
    );
    return () => { live = false; };
  }, [p, active, landed, saves]);
  useEffect(() => { if (error) alert.current?.focus(); }, [error]);
  useEffect(() => {
    if (place.current === null) return;
    (box.current?.querySelectorAll<HTMLElement>(".sc-group summary")[place.current] ?? head.current)?.focus();
    place.current = null;
  }, [saves]);

  useEffect(() => {
    const sha = look.current;
    if (!sha) return;
    look.current = null;
    const row = [...(box.current?.querySelectorAll<HTMLDetailsElement>("details[data-sha]") ?? [])].find((d) => d.dataset.sha === sha);
    if (row) { row.open = true; row.querySelector("summary")?.focus(); return; }
    setSaid("Files checked. Nothing was flagged and it is not in the sample, so it is no longer listed.");
    head.current?.focus();
  }, [review]);

  const act = (answer: Promise<SpotReview>, words: string, at: number, then?: () => void) => {
    setBusy(true); setError(null); setSaid("");
    answer.then(
      (r) => { place.current = at; setReview(r); setSaid(words); then?.(); setSaves((n) => n + 1); },
      // the list may have moved on, as when the change has a new flag
      (e) => { setError(String(e?.message ?? e)); setSaves((n) => n + 1); },
    ).finally(() => setBusy(false));
  };
  const set = (on: boolean, rate: number, days: number | null = null) => act(api.setSpotChecks(p, on, rate, days), days ? `The last ${days} days are included.` : on ? "Spot checks are on." : "Spot checks are off.", -1);
  const decide: Decide = (pick, verdict) => {
    const sha = pick.change.sha;
    const at = [...(box.current?.querySelectorAll("details[data-sha]") ?? [])].findIndex((d) => d.getAttribute("data-sha") === sha);
    act(api.spotVerdict(p, sha, verdict, notes[sha] ?? "", pick.flags), verdict === "pass" ? "Saved: passed." : "Saved: failed.", at, () => setNotes(({ [sha]: _, ...rest }) => rest));
  };
  const checkFiles = (pick: SpotPick) => {
    const { sha, how } = pick.change;
    setBusy(true); setError(null); setSaid("Checking files…");
    api.landedFiles(p, useGh, sha, how.kind === "pull" ? how.number : null).then(
      ({ recordWarning, ...files }) => {
        pages.update<Landed>(key, (l) => ({ ...l, rows: l.rows.map((r) => (r.sha === sha ? withFiles(r, files) : r)) }));
        // from the record, since there may be no list of what landed to change
        if (recordWarning) setError(recordWarning);
        else if (files.state !== "notChecked") { look.current = sha; setSaves((n) => n + 1); }
        setSaid(files.state === "notChecked" ? `The files could not be checked${files.note ? `: ${files.note}` : "."}` : "Files checked.");
      },
      (e) => { setSaid(""); setError(String(e?.message ?? e)); },
    ).finally(() => setBusy(false));
  };
  /** One after the other, so GitHub is not asked for everything at once. Stops at the first that cannot be read. */
  const checkAll = async (picks: SpotPick[]) => {
    setBusy(true); setError(null);
    let done = 0;
    let why = "";
    const read = new Map<string, Awaited<ReturnType<typeof api.landedFiles>>>();
    try {
      for (const { change: { sha, how } } of picks) {
        if (!here.current) return;
        setSaid(`Checking files: ${done + 1} of ${picks.length}…`);
        const got = await api.landedFiles(p, useGh, sha, how.kind === "pull" ? how.number : null);
        if (got.recordWarning) { setError(got.recordWarning); break; }
        if (got.state === "notChecked") { why = got.note ?? "the files could not be read"; break; }
        read.set(sha, got);
        done++;
      }
    } catch (e) {
      setError(String((e as Error)?.message ?? e));
    }
    if (!here.current) return;
    pages.update<Landed>(key, (l) => ({ ...l, rows: l.rows.map((r) => {
      const got = read.get(r.sha);
      if (!got) return r;
      const { recordWarning: _, ...files } = got;
      return withFiles(r, files);
    }) }));
    setSaid(`Files checked for ${done} of ${picks.length}.${why ? ` Stopped: ${why}.` : ""}`);
    if (done) place.current = -1;
    setSaves((n) => n + 1);
    setBusy(false);
  };

  return (
    <div className="ld" ref={box}>
      {error && <p ref={alert} tabIndex={-1} role="alert">⚠ {masked ? "That did not work. The reason is hidden." : error}</p>}
      {unread && <p role="alert">⚠ {masked ? "The spot checks could not be read." : unread}</p>}
      <p className="muted" role="status">{!review && !unread ? "Reading the saved record…" : said}</p>
      {review?.on && <Freshness entry={entry} onRefresh={refresh} />}
      {review?.on && entry.error && <p role="alert">⚠ {masked ? "What landed could not be read." : entry.error}</p>}
      {warning && <p role="alert">⚠ {masked ? HIDDEN_WARNING : warning}</p>}
      {review && <SpotList incomplete={review.on && (!landed || !!warning || !!entry.error || !!entry.problem)} review={review} items={p.items} branch={landed?.defaultBranch ?? null} masked={masked} busy={busy} notes={notes} head={head}
        onNote={(sha, note) => setNotes((n) => ({ ...n, [sha]: note }))} onSet={set} onDecide={decide} onItem={onItem} onLanded={onLanded} onFiles={useGh ? checkFiles : undefined} onAllFiles={useGh ? (picks) => void checkAll(picks) : undefined} />}
    </div>
  );
}

interface ListProps {
  review: SpotReview; /** What landed was not read, or not saved. */ incomplete?: boolean; items: Item[]; branch: string | null; masked: boolean; busy: boolean; notes: Record<string, string>;
  head?: React.Ref<HTMLHeadingElement>; onNote: (sha: string, note: string) => void; onSet: (on: boolean, rate: number, days?: number | null) => void; onDecide: Decide;
  onItem: (id: string) => void; onLanded: () => void; onFiles?: (pick: SpotPick) => void; onAllFiles?: (picks: SpotPick[]) => void;
}

/** Renders from its props alone, so it renders in a test. */
export function SpotList(props: ListProps) {
  const { review, masked, busy, head, onSet, onLanded } = props;
  const [draft, setDraft] = useState<number | null>(null);
  const [back, setBack] = useState(false);
  const rate = draft ?? review.rate;
  const { status } = review;
  const missing = unreadText(review);
  const headline = spotHeadline(review, props.incomplete);
  // a reason is given only when the list is known to be whole
  const empty = missing || headline !== spotHeadline({ ...review, status: { ...status, warning: null, truncated: false, damaged: 0, unknownKinds: 0 } }) ? "" : emptyText(review);
  const choose = (
    <label className="sc-rate">Check <Select value={String(rate)} onChange={(e) => setDraft(Number(e.target.value))}>
      {ratesWith(review.rate).map((r) => <Select.Option key={r} value={String(r)}>{rateText(r).toLowerCase()}</Select.Option>)}
    </Select></label>
  );
  return (
    <>
      <div className="ld-head">
        <h2 ref={head} tabIndex={-1}>{review.on || review.queue.length ? headline : "Spot checks are off"}</h2>
        {(review.passed > 0 || review.failed > 0 || review.on) && <span className="muted small">{spotSummary(review)}</span>}
      </div>
      {problemTexts(masked && status.warning ? { ...status, warning: HIDDEN_WARNING } : status).map((t) => <p key={t} role="status">⚠ {t}</p>)}
      {empty && <p className="muted">{empty}</p>}
      <div className="panel sc-set">
        {!review.on && <p>A spot check is you looking at a change that landed. When this is on, the app lists every flagged change, any it could not read in full and a fixed share of the rest, and saves your verdict to this project's record.</p>}
        <div className="ld-range">
          {choose}
          {review.on
            ? <>{rate !== review.rate && <Button variant="primary" disabled={busy} onClick={() => onSet(true, rate)}>Save share</Button>}<Button disabled={busy} onClick={() => onSet(false, review.rate)}>Switch off</Button>
              {canGoBack(review) && rate === review.rate && <Button disabled={busy} onClick={() => onSet(true, review.rate, BACK_DAYS)}>Include the last {BACK_DAYS} days</Button>}</>
            : <>
              <label><input type="checkbox" checked={back} onChange={(e) => setBack(e.target.checked)} /> Include the last {BACK_DAYS} days</label>
              <Button variant="primary" disabled={busy} onClick={() => onSet(true, rate, back ? BACK_DAYS : null)}>Switch on spot checks</Button>
            </>}
        </div>
        <p className="muted small">{review.on && review.since ? `On since ${localDay(new Date(review.since))}. ` : ""}{review.on && review.from !== null ? `What landed from ${localDay(new Date(review.from * 1000))} is included; otherwise only` : "Only"} what lands while this is on is listed, and a new share counts from then on. A pass records that you looked, not that the change is correct.</p>
      </div>
      {missing && <p>⚠ {missing} <button type="button" className="linkbtn" onClick={onLanded}>Load older changes in Landed</button></p>}
      {groups(review.queue).map((g) => (
        <section key={g.title} className="sc-group">
          <h3>{g.title} ({g.picks.length})</h3>
          <p className="muted small">{g.hint}</p>
          {props.onAllFiles && g.unread.length > 1 && <p><button type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) props.onAllFiles!(g.unread); }}>Check the files of these {g.unread.length}</button></p>}
          <ul className="ld-rows panel">{g.picks.map((k) => <Pick key={k.change.sha} pick={k} {...props} />)}</ul>
        </section>
      ))}
      {review.done.length > 0 && (
        <section className="sc-group">
          <h3>Checked ({review.passed + review.failed})</h3>
          {review.done.length < review.passed + review.failed && <p className="muted small">The newest {review.done.length} are listed. The rest are in Landed, under Saved record.</p>}
          <ul className="ld-rows panel">{review.done.map((k) => <Pick key={k.change.sha} pick={k} {...props} />)}</ul>
        </section>
      )}
    </>
  );
}

function Pick({ pick, items, branch, masked, busy, notes, onNote, onDecide, onItem, onFiles }: { pick: SpotPick } & ListProps) {
  const { change: c, flags, unknown, url } = pick;
  const verdicts = c.verdicts ?? [];
  const last = verdicts.at(-1);
  const note = notes[c.sha] ?? "";
  const long = noteTooLong(note);
  // a note that cannot be seen is not saved
  const hidden = masked && note !== "";
  const field = useId();
  return (
    <li>
      <details data-sha={c.sha}>
        <summary className="ld-row">
          <span className="ld-title">{masked ? HIDDEN_TEXT : c.title || "(no title)"}</span>
          <span className="ld-meta">
            {last && !pick.waiting && <b data-tone={last.verdict === "pass" ? "ok" : "bad"}>{SPOT_WORD[last.verdict]}</b>}
            {last && pick.waiting && <b data-tone="warn">⚠ {againText(pick)}</b>}
            {flags.length > 0 && <span data-tone="warn"><span aria-hidden="true">⚠</span> {flags.map(flagText).join(", ")}</span>}
            {unknown.map((u) => <span key={u}><span aria-hidden="true">?</span> {unknownText(u)}</span>)}
            <span>{c.when === null ? "date unknown" : ago(c.when)}</span>
            <span>{howText(c.how, branch, masked)}</span>
          </span>
        </summary>
        <div className="ld-more sc-form">
          <dl className="facts">
            <dt>What was asked?</dt>
            <dd>{c.items.length === 0 ? "No linked work item, so there is only the title to go by." : <ul>{c.items.map(({ id }) => {
              const item = itemOf(items, id);
              const name = id.startsWith("#") ? "An item without an id" : id;
              if (!item) return <li key={id}>{name} <span className="muted">(not in the task list now)</span></li>;
              return <li key={id}><button type="button" className="linkbtn" onClick={() => onItem(item.id)}>{masked ? `${name}: ${HIDDEN_TEXT}` : item.text}</button></li>;
            })}</ul>}</dd>
            <dt>What changed?</dt>
            <dd>
              {c.commits} {c.commits === 1 ? "commit" : "commits"} · <code>{c.sha.slice(0, 7)}</code> · <Said m={checksOf(c.how.kind, c.checks)} />
              {url && (masked ? <p className="muted">🔒 {UNLOCK} to open it on GitHub.</p> : <p><button type="button" className="linkbtn" onClick={() => void api.openUrl(url)}>See the change on GitHub</button></p>)}
              {c.files === null && onFiles && <p><button type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) onFiles(pick); }}>Check its files for risks</button></p>}
            </dd>
            <dt>Was it tried?</dt><dd>Run it yourself, or find proof that someone did. Passing checks are not the same as trying it.</dd>
            <dt>Anything unexpected?</dt><dd>Look for files, settings or behaviour that nobody asked for.</dd>
            {verdicts.length > 0 && <><dt>Said before</dt><dd><SpotHistory sha={c.sha} verdicts={verdicts} masked={masked} /></dd></>}
          </dl>
          {masked ? <p className="muted">🔒 {note ? "The note you started is hidden. " : ""}{UNLOCK} to {note ? "see it and save a verdict" : "add a note"}.</p> : <>
            <label htmlFor={field}>Note (optional)</label>
            <textarea id={field} rows={3} value={note} aria-invalid={long} onChange={(e) => onNote(c.sha, e.target.value)} />
          </>}
          {long && <p role="alert">⚠ The note is longer than {MAX_NOTE} characters.</p>}
          <div className="ld-range">
            <Button disabled={busy || long || hidden} onClick={() => onDecide(pick, "pass")}>✓ Pass</Button>
            <Button variant="danger" disabled={busy || long || hidden} onClick={() => onDecide(pick, "fail")}>✕ Fail</Button>
            <span className="muted small">{last ? "A new verdict is added; the earlier one is kept." : "Saved on this computer only. It cannot be edited later, only followed by a new one."}</span>
          </div>
        </div>
      </details>
    </li>
  );
}
