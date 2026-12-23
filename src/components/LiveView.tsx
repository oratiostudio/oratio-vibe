import { useEffect, useMemo, useRef, useState } from "react";
import type { Slot } from "../lib/useProjects";
import type { RunnerAudit, RunnerControl, RunnerLive } from "../lib/types";
import { api } from "../lib/api";
import { useAmounts } from "../lib/amounts";
import { doneNote, emptyNote, privateRepository, pullKey, refusedNote, settled, type PullRead } from "../lib/live";
import { LiveLanes, RunnerControls } from "./LiveLanes";
import { AuditLog } from "./AuditLog";
import { ApproveItem } from "./ApproveItem";

const POLL_MS = 5_000;
const PULL_MS = 60_000;

/** The lead runner's jobs and audit log, read over its local socket only while this view is open. A control is sent only on a click. */
export function LiveView({ slots, useGh, paused = false, hidePrivate }: { /** Read once when opened and after a click, not again by itself. */ paused?: boolean; slots: Record<string, Slot>; useGh: boolean; hidePrivate: boolean }) {
  const { hidden } = useAmounts();
  const projects = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const [reply, setReply] = useState<RunnerLive | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now() / 1000);

  const [audit, setAudit] = useState<RunnerAudit | null>(null);
  // Counts the controls sent, so that each one is followed by a fresh read.
  const [sent, setSent] = useState(0);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [done, setDone] = useState<RunnerControl | null>(null);

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const read = () => Promise.all([
      api.runnerLive().then(
        (r) => { if (live) { setReply(r); setError(null); } },
        (e) => { if (live) { setReply(null); setError(e instanceof Error ? e.message : String(e)); } },
      ),
      // An older runner refuses this one; the jobs still show.
      api.runnerAudit().then((r) => { if (live) setAudit(r); }, () => { if (live) setAudit(null); }),
    ]).finally(() => { if (live) { setNow(Date.now() / 1000); if (!paused) timer = setTimeout(read, POLL_MS); } });
    read();
    return () => { live = false; clearTimeout(timer); };
  }, [sent, paused]);

  const send = (control: RunnerControl) => {
    setBusy(true);
    setRefusal(null);
    setDone(null);
    api.runnerControl(control)
      .then((r) => { if (r.type === "refused") setRefusal(refusedNote(control, r)); else setDone(control); }, (e) => setRefusal(e instanceof Error ? e.message : String(e)))
      .finally(() => { setBusy(false); setSent((n) => n + 1); });
  };
  const masked = (repository: string) => hidePrivate && privateRepository(repository, projects);

  // Pull requests are asked about far less often than the runner, and one at a time.
  const [pulls, setPulls] = useState<Record<string, PullRead>>({});
  const final = useRef(new Set<string>());
  const jobs = reply?.type === "live" ? reply.jobs : [];
  const wanted = jobs.flatMap((j) => (pullKey(j) ? [pullKey(j)!] : [])).join(" ");
  useEffect(() => {
    if (!useGh || !wanted) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const read = async () => {
      for (const key of wanted.split(" ")) {
        if (final.current.has(key)) continue;
        const [repository, number] = key.split("#");
        const got: PullRead = await api.runnerPull(repository, Number(number)).then((view) => ({ view }), (e) => ({ error: String(e) }));
        if (!live) return;
        setPulls((m) => ({ ...m, [key]: got }));
        if (got.view && settled(got.view)) final.current.add(key);
      }
      if (!paused) timer = setTimeout(read, PULL_MS);
    };
    read();
    return () => { live = false; clearTimeout(timer); };
  }, [useGh, wanted, paused]);

  const note = reply && emptyNote(reply);
  const confirmed = doneNote(done, reply);
  const lanes = jobs.map((job) => {
    const key = pullKey(job);
    return { job, masked: masked(job.job.repository), pull: useGh && key ? pulls[key] : undefined };
  });

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">Live</h2>
        {reply?.type === "live" && <span className="muted small">{reply.running} running{reply.truncated && " · older jobs are not shown"}</span>}
      </div>
      <p className="muted small">Read from the background runner on this computer. If it is not running, <code>project-runner stop</code> still stops it.</p>
      {error && <p className="small">⚠ {error}</p>}
      {refusal && <p className="small" role="alert">⚠ {refusal}</p>}
      {confirmed && <p className="small" role="status">{confirmed}</p>}
      {!reply && !error && <div className="empty">Asking the runner…</div>}
      {reply && (
        <RunnerControls
          stopped={reply.type === "live" && reply.stopped}
          repositories={reply.type === "live" ? reply.repositories : []}
          paused={reply.type === "live" ? reply.paused : []}
          masked={masked}
          send={send}
          busy={busy}
        />
      )}
      {reply?.type === "live" && (
        <details>
          <summary>Approve an item</summary>
          <ApproveItem repositories={reply.repositories} masked={masked} send={send} busy={busy} />
        </details>
      )}
      {note ? <div className="empty">{note}</div> : <LiveLanes lanes={lanes} now={now} useGh={useGh} hideAmounts={hidden} send={send} busy={busy} />}
      {audit?.type === "audit" && (
        <details>
          <summary>History of changes</summary>
          <AuditLog entries={audit.entries} truncated={audit.truncated} masked={masked} />
        </details>
      )}
    </div>
  );
}
