import { useEffect, useState } from "react";
import { Button } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import template from "../../crates/project-core/src/flows_template.md?raw";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { flowsNote, itemTitle, missingOf, screensNote, STATE_TEXT, WHY_SKIPPED, type Flow, type Review, type Screens, type ScreensChange } from "../lib/designReview";
import { HIDDEN_TEXT } from "../lib/org";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

const said = (e: unknown) => String((e as Error)?.message ?? e);

/** Plan, Design review: the key user flows, the screens of each change and the owner's approval of them. */
export function DesignReviewView({ p, masked }: { p: Project; masked: boolean }) {
  const [review, setReview] = useState<Review | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.designReview(p).then((r) => { if (live) { setReview(r); setErr(null); } }, (e) => { if (live) { setReview(null); setErr(said(e)); } });
    return () => { live = false; };
  }, [p, remote, asked]);
  return (
    <section className="panel" aria-label="Design review">
      <div className="ph"><h2>Design review</h2></div>
      <p className="pnote">Read from the project's <code>docs/FLOWS.md</code> and <code>docs/screens</code>. The app takes no screenshots and does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports. Your approval is kept in the app, not in the project.</p>
      {remote && <p className="pnote">This repository is not checked out here, so its flows and screens were not read.</p>}
      {err !== null && <p className="pnote" role="alert">The page could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {!remote && !review && err === null && <p className="pnote" role="status">Reading…</p>}
      {!remote && review && <DesignReviewBody p={p} review={review} masked={masked} onChanged={() => setAsked((n) => n + 1)} />}
    </section>
  );
}

/** Without the effect that reads, so it renders in a test. */
export function DesignReviewBody({ p, review, masked, onChanged }: { p: Project; review: Review; masked: boolean; onChanged: () => void }) {
  const c = useCopy();
  const { flows } = review;
  const note = flowsNote(flows);
  const none = screensNote(review);
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read the flows and see the screens. This hides them on this screen only.</p>}
      <div className="briefparts">
        <section aria-label="Key user flows">
          <h3>Key user flows</h3>
          {note && <p className="muted" role="note">{note}</p>}
          {flows.flows.map((f) => <FlowCard key={f.line} f={f} masked={masked} />)}
          {flows.more && <p className="muted small">Shortened: the file has more flows.</p>}
        </section>
        {!flows.unread && (!flows.flows.length || flows.flows.some((f) => missingOf(f).length > 0)) && (
          <details className="dtemplate">
            <summary>{flows.found ? "Template: how docs/FLOWS.md is written" : "Template for docs/FLOWS.md"}</summary>
            <pre className="starterbox" tabIndex={0}>{template}</pre>
            <div className="actions">
              <Button leadingVisual={CopyIcon} onClick={() => c.copy(template, template)}>{c.done === template ? "Copied ✓" : "Copy template"}</Button>
            </div>
          </details>
        )}
        <section aria-label="Screens of each change">
          <h3>Screens of each change</h3>
          {none && <p className="muted" role="note">{none}</p>}
          {review.others > 0 && <p className="muted small">Not shown: {review.others} in docs/screens whose name is not an item id.</p>}
        </section>
        {review.changes.map((x) => <ChangeCard key={x.item} p={p} change={x} masked={masked} onChanged={onChanged} />)}
      </div>
    </>
  );
}

function FlowCard({ f, masked }: { f: Flow; masked: boolean }) {
  const missing = missingOf(f);
  const text = (t: string) => (masked ? HIDDEN_TEXT : t);
  return (
    <div className="dflow">
      <h4>{f.name ? text(f.name) : "A flow without a name"}</h4>
      {f.who !== null && <p>Who: {text(f.who)}</p>}
      {f.goal !== null && <p>Goal: {text(f.goal)}</p>}
      {f.steps.length > 0 && (masked ? <p>{f.steps.length} {f.steps.length === 1 ? "step" : "steps"}</p> : <ol>{f.steps.map((s, n) => <li key={n}>{s}</li>)}</ol>)}
      {missing.length > 0 && <p className="muted">Not written down: {missing.join(", ")}.</p>}
      {f.more && <p className="muted small">The file says more here than is shown.</p>}
      {!masked && <p className="muted small"><code>docs/FLOWS.md:{f.line}</code></p>}
    </div>
  );
}

function ChangeCard({ p, change, masked, onChanged }: { p: Project; change: ScreensChange; masked: boolean; onChanged: () => void }) {
  const [open, setOpen] = useState(false);
  const [set, setSet] = useState<Screens | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { item } = change;
  const show = open && !masked;
  // also when the page was read again: `change` is a new one then
  useEffect(() => {
    if (!show) { setSet(null); return; }
    let live = true;
    api.screens(p, item).then((s) => { if (live) { setSet(s); setErr(null); } }, (e) => { if (live) { setSet(null); setErr(said(e)); } });
    return () => { live = false; };
  }, [p, item, change, show]);
  const act = (work: Promise<void>) => {
    setBusy(true);
    setFailed(null);
    // read again after a refusal too: the screens may be others now
    work.catch((e) => setFailed(said(e))).finally(() => { setBusy(false); onChanged(); });
  };
  return (
    <section aria-label={`Screens of ${item}`}>
      <h3>{item}: {itemTitle(p, item, masked)}</h3>
      <p>{STATE_TEXT[(show && set?.state) || change.state]}</p>
      {err !== null && !masked && <p role="alert">The screens could not be read: {err}</p>}
      {failed !== null && !masked && <p role="alert">That did not work: {failed}</p>}
      {!masked && <div className="actions"><Button aria-expanded={open} onClick={() => { setOpen(!open); setErr(null); setFailed(null); }}>{open ? "Hide screens" : "Show screens"}</Button></div>}
      {show && !set && err === null && <p role="status">Reading…</p>}
      {show && set && <ScreensBody item={item} set={set} busy={busy} onApprove={(digest) => act(api.approveScreens(p, item, digest))} onWithdraw={() => act(api.withdrawScreens(p, item))} />}
    </section>
  );
}

/** The images as they were read, and the approval of exactly these. Never drawn under Hide private. */
export function ScreensBody({ item, set, busy, onApprove, onWithdraw }: { item: string; set: Screens; busy: boolean; onApprove: (digest: string) => void; onWithdraw: () => void }) {
  const { digest, state } = set;
  return (
    <>
      {!set.images.length && !set.skipped.length && <p className="muted">The folder is empty.</p>}
      {set.images.map((i) => (
        <figure key={i.name} className="dscreen">
          <img src={i.src} alt={`Screen ${i.name} of ${item}`} />
          <figcaption className="muted small">{i.name}</figcaption>
        </figure>
      ))}
      {set.skipped.length > 0 && (
        <div role="note">
          <p>⚠ Not shown, so these screens cannot be approved. Take these files out of the folder or replace them:</p>
          <ul>{set.skipped.map((s, n) => <li key={n}><code>{s.name}</code>: {WHY_SKIPPED[s.why]}</li>)}</ul>
        </div>
      )}
      <div className="actions">
        {digest !== null && (state === "open" || state === "changed") && <Button variant="primary" disabled={busy} onClick={() => onApprove(digest)}>Approve these screens</Button>}
        {(state === "approved" || state === "changed") && <Button disabled={busy} onClick={onWithdraw}>Withdraw approval</Button>}
      </div>
    </>
  );
}
