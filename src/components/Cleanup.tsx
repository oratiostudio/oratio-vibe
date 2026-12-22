import { useCallback, useEffect, useState } from "react";
import { Button, Checkbox, Dialog, Flash } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { UNLOCK } from "../lib/board";
import { ackText, buildRequests, candidateKey, missingAcks } from "../lib/cleanup";
import type { CleanupCandidate, CleanupOutcome, CleanupView, Project } from "../lib/types";
import { useCopy } from "./ui";

const scanRoot = (): string => { try { return localStorage.getItem("pe.root") ?? ""; } catch { return ""; } };

/** What a masked project shows in place of the list, results and review: every one of them names branches and folders,
 *  and nothing should be removed by someone who cannot read what it is. */
export function CleanupHidden({ ready, notOffered }: { ready: number; notOffered: number }) {
  return <p className="muted small">{ready} ready to clean up, {notOffered} listed but not offered. 🔒 {UNLOCK} to read, review and run cleanup.</p>;
}

/** Guarded cleanup. Off for every project until switched on here; nothing runs until the owner confirms a listed set of commands. */
export function Cleanup({ p, useGh, onChanged, masked }: { p: Project; useGh: boolean; onChanged: () => void; masked: boolean }) {
  const [view, setView] = useState<CleanupView | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [acked, setAcked] = useState<Set<string>>(new Set());
  const [review, setReview] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<CleanupOutcome[] | null>(null);
  const c = useCopy();

  const load = useCallback(() => {
    if (!isDesktop) return;
    api.cleanupPlan(p.path, useGh).then((v) => { setView(v); setErr(null); }).catch((e) => setErr(String(e?.message ?? e)));
  }, [p.path, useGh]);
  useEffect(() => { setSelected(new Set()); setAcked(new Set()); load(); }, [load]);

  if (!isDesktop) return <p className="muted small">Cleanup needs the desktop app. It is never offered over MCP or the command line.</p>;
  if (err) return <Flash variant="danger">{masked ? "Cleanup could not be read." : err}</Flash>;
  if (!view) return <p className="muted small">Looking for finished worktrees…</p>;

  const all = view.plan.candidates;
  const chosen = all.filter((x) => selected.has(candidateKey(x)));
  const toggle = (set: Set<string>, setter: (s: Set<string>) => void, x: CleanupCandidate, on: boolean) => { const s = new Set(set); if (on) s.add(candidateKey(x)); else s.delete(candidateKey(x)); setter(s); };
  const missing = missingAcks(all, selected, acked);

  const confirm = async () => {
    setBusy(true);
    try {
      const out = await api.cleanupRun(scanRoot(), p.path, useGh, buildRequests(all, selected, acked));
      setDone(out); setReview(false); setSelected(new Set()); setAcked(new Set());
      load(); onChanged();
    } catch (e) {
      setDone([{ kind: "prune", target: "", label: "Nothing ran", command: "", ok: false, message: String((e as Error)?.message ?? e), undo: null }]); setReview(false);
    } finally { setBusy(false); }
  };

  return (
    <section className="cleanup" aria-label="Cleanup">
      <h2 className="h2">Cleanup</h2>
      <p className="muted small">
        Read-only by default. Turning this on lets this app remove finished worktrees and branches of <b>{p.name}</b>, after you confirm each batch. Every removal is checked again by
        the worktree-core library right before it runs, and the commands to undo it are kept in this app's data folder. Nothing is ever pushed or fetched. A branch that was squash-merged is offered only when GitHub (asked through the <code>gh</code> command, read-only) says a pull request merged exactly its latest commit, and GitHub is asked again just before it is deleted.
      </p>
      <label className="cleanswitch">
        <Checkbox checked={view.enabled} onChange={(e) => api.setCleanupEnabled(p.path, e.target.checked).then(load).catch((x) => setErr(String(x?.message ?? x)))} />
        {" "}Allow cleanup in {p.name}
      </label>
      {view.liveError && <p className="muted small">Live check unavailable{!masked && `: ${view.liveError}`}. Removing a worktree then needs you to tick a box to confirm.</p>}

      {masked ? <CleanupHidden ready={all.length} notOffered={view.plan.notOffered.length} /> : <>
      {all.length === 0 && <p className="muted">Nothing is ready to clean up. A worktree or branch is offered only when it is safe to remove and its items are done or its run log entry is merged.</p>}
      <div className="list">
        {all.map((x) => (
          <div key={candidateKey(x)} className="row cand">
            <Checkbox aria-label={`Select: ${x.label}`} disabled={!view.enabled} checked={selected.has(candidateKey(x))} onChange={(e) => toggle(selected, setSelected, x, e.target.checked)} />
            <span className="grow"><b>{x.label}</b>{x.reason && <span className="muted"> · {x.reason}</span>}<br /><code className="muted small">{x.command}</code></span>
            {ackText(x) && <span className="muted small">needs your OK</span>}
          </div>
        ))}
      </div>
      {all.length > 0 && !view.enabled && <p className="muted small">Turn the switch on to select these.</p>}
      {view.enabled && <div className="actions"><Button variant="danger" disabled={chosen.length === 0} onClick={() => setReview(true)}>Review {chosen.length} selected…</Button></div>}

      {view.plan.notOffered.length > 0 && (
        <>
          <h3 className="h3">Listed but not offered</h3>
          <ul className="reasons">{view.plan.notOffered.map((n, i) => <li key={i}><b>{n.label}</b>: {n.why}</li>)}</ul>
        </>
      )}

      {done && (
        <div className="cleandone">
          <h3 className="h3">Result</h3>
          {done.map((o, i) => (
            <Flash key={i} variant={o.ok ? "success" : "danger"} className="actionflash">
              <b>{o.label}</b>: {o.message}
              {o.undo && <><br />Undo: <code>{o.undo}</code> <button className="linkbtn" onClick={() => c.copy(`undo${i}`, o.undo!)}>{c.done === `undo${i}` ? "Copied ✓" : "Copy"}</button></>}
            </Flash>
          ))}
          <p className="muted small">Undo commands are also kept in this app's data folder (cleanup-undo.log).</p>
        </div>
      )}

      {review && (
        <Dialog title={`Run ${chosen.length} cleanup action${chosen.length === 1 ? "" : "s"}?`} onClose={() => setReview(false)} footerButtons={[
          { buttonType: "default", content: "Cancel", onClick: () => setReview(false) },
          { buttonType: "danger", content: busy ? "Running…" : "Run these commands", disabled: busy || missing.length > 0, onClick: confirm },
        ]}>
          <p className="small">Exactly these commands will run. Each is checked again first, and refused if anything has changed.{chosen.some((x) => x.kind === "deleteMergedByPr") && " Branches merged by a pull request are proved with GitHub again first, through gh."}</p>
          {chosen.map((x) => (
            <div key={candidateKey(x)} className="cleanreview">
              <b>{x.label}</b>{x.reason && <span className="muted"> · {x.reason}</span>}
              <pre className="starterbox">{x.command}</pre>
              {x.undo && <p className="muted small">Undo: <code>{x.undo}</code></p>}
              {ackText(x) && (
                <label className="small"><Checkbox checked={acked.has(candidateKey(x))} onChange={(e) => toggle(acked, setAcked, x, e.target.checked)} /> {ackText(x)}</label>
              )}
            </div>
          ))}
        </Dialog>
      )}
      </>}
    </section>
  );
}
