import { Button, Flash } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { draftText, isOld, OLD_DAYS, waiting, waitingText, type AiDraft, type AiDrafts } from "../lib/aiDrafts";
import { api } from "../lib/api";
import { ago } from "../lib/format";
import { rowsText } from "../lib/gaps";
import { proposedText } from "../lib/proposals";
import { Modal } from "./Modal";
import { ProposalList } from "./Proposals";
import { useCopy } from "./ui";

/** A line on Home while a draft waits, and one while a proposed decision or risk does. */
export function AiDraftsNote({ state, hidePrivate, onOpen }: { state: AiDrafts | null; hidePrivate: boolean; onOpen: () => void }) {
  if (!state) return null;
  return (
    <>
      {waiting(state.drafts).length > 0 && <section className="panel ai-note" aria-label="Project drafts"><span>{waitingText(state.drafts, hidePrivate)}.</span><Button onClick={onOpen}>See drafts</Button></section>}
      {state.proposed.length > 0 && <section className="panel ai-note" aria-label="Proposed decisions and risks"><span>{proposedText(state.proposed, hidePrivate)}.</span><Button onClick={onOpen}>See proposals</Button></section>}
    </>
  );
}

/** The switch, and every draft with what the owner can do about it. */
export function AiDraftsDialog({ state, hidePrivate, onChange, shown, onReview, onAdd, onClose }: { state: AiDrafts; /** Whether the app has read the project in this folder. */ shown: (path: string) => boolean; hidePrivate: boolean; onChange: (s: AiDrafts) => void; onReview: (d: AiDraft) => void; onAdd: (d: AiDraft) => void; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  useEffect(() => { head.current?.focus(); }, []);
  const run = (f: Promise<AiDrafts>) => {
    setBusy(true); setError(null);
    f.then(onChange, (e) => setError(String(e?.message ?? e))).finally(() => setBusy(false));
  };
  return (
    <Modal label="AI drafts" contentKey="drafts" onClose={onClose} lead={<b>AI drafts</b>}>
      <div className="survey newp">
        <h3 ref={head} tabIndex={-1}>Projects drafted by an AI tool</h3>
        <p>An AI tool that is connected over MCP can suggest answers and texts for a new project. Nothing is decided and no file is created until you have looked at it here.</p>
        <label className="ai-switch"><input type="checkbox" checked={state.on} disabled={busy} onChange={(e) => run(api.allowAiDrafts(e.target.checked))} /> <span><b>Let connected AI tools draft projects</b><span className="hsub">They can save drafts in this app&apos;s own folder, and nothing in a project. Turning it off keeps the drafts you have.</span></span></label>
        <label className="ai-switch"><input type="checkbox" checked={state.propose} disabled={busy} onChange={(e) => run(api.allowProposals(e.target.checked))} /> <span><b>Let connected AI tools propose decisions and risks</b><span className="hsub">For the projects you scan. They are saved in this app&apos;s own folder and count as nothing until you copy a row into the project&apos;s file. You see them here and in the project, under Define, Decisions and risks. Turning it off keeps those you have.</span></span></label>
        {(error ?? state.error) && <Flash variant="danger"><span role="alert">{error ?? state.error}</span></Flash>}
        {hidePrivate && state.drafts.length > 0 ? <p>Turn off &quot;Hide private&quot; to see the drafts.</p> : <DraftList drafts={state.drafts} on={state.on} busy={busy} shown={shown} onReview={onReview} onAdd={onAdd} onRemove={(id) => run(api.removeAiDraft(id))} />}
        {state.proposed.length > 0 && <><h3>Proposed decisions and risks</h3><ProposalList named list={state.proposed} masked={hidePrivate} busy={busy} onDiscard={(id) => { head.current?.focus(); run(api.discardProposal(id).then(api.aiDrafts)); }} /></>}
      </div>
    </Modal>
  );
}

export function DraftList({ drafts, on, busy, shown, onReview, onAdd, onRemove }: { drafts: AiDraft[]; on: boolean; busy: boolean; shown: (path: string) => boolean; onReview: (d: AiDraft) => void; /** Its work items, to the project made from it. */ onAdd: (d: AiDraft) => void; onRemove: (id: string) => void }) {
  const c = useCopy();
  const [asking, setAsking] = useState<string | null>(null);
  // the keyboard goes along when the buttons change
  const [kept, setKept] = useState<string | null>(null);
  const now = Date.now() / 1000;
  if (!drafts.length) return <p className="muted">{on ? "No drafts yet. Ask your AI tool to draft a project with Oratio Vibe." : "No drafts."}</p>;
  return (
    <ul className="survey-list ai-list">
      {drafts.map((d) => (
        <li key={d.id}>
          <div className="hbody">
            <span className="htitle">{d.name}</span>
            <span className="hsub">{draftText(d)} Changed {ago(d.updated)}.{isOld(d, now) && ` Nothing changed for ${OLD_DAYS} days or more: delete it if you do not need it.`}</span>
            {d.items.length > 0 && <details><summary>Show the work items</summary><p className="hsub">Add these to your roadmap if you agree. You see the change before it is saved.{d.project && !shown(d.project) && " First scan the folder that holds the project."}</p><ul className="ai-items">{d.items.map((i) => <li key={i}>{i}</li>)}</ul></details>}
          </div>
          <div className="survey-acts">
            {asking === d.id ? (
              <>
                <Button key="yes" variant="danger" disabled={busy} aria-label={`Delete the draft: ${d.name}`} onClick={() => { setAsking(null); onRemove(d.id); }}>Delete the draft</Button>
                <Button key="no" autoFocus aria-label={`Keep it: ${d.name}`} onClick={() => { setKept(d.id); setAsking(null); }}>Keep it</Button>
              </>
            ) : (
              <>
                {!d.project && <Button variant="primary" aria-label={`Review: ${d.name}`} onClick={() => onReview(d)}>Review</Button>}
                {d.project && shown(d.project) && d.items.length > 0 && <Button variant="primary" aria-label={`Add the work items: ${d.name}`} onClick={() => onAdd(d)}>Add items</Button>}
                {d.items.length > 0 && <Button aria-label={`Copy the work items: ${d.name}`} onClick={() => c.copy(d.id, rowsText(d.items))}>{c.done === d.id ? "Copied ✓" : "Copy items"}</Button>}
                <Button key="delete" autoFocus={kept === d.id} disabled={busy} aria-label={`Delete: ${d.name}`} onClick={() => { setKept(null); setAsking(d.id); }}>Delete</Button>
              </>
            )}
          </div>
        </li>
      ))}
    </ul>
  );
}
