import { useEffect, useMemo, useRef, useState } from "react";
import type { Slot } from "../lib/useProjects";
import type { RunnerLive } from "../lib/types";
import { api } from "../lib/api";
import { useAmounts } from "../lib/amounts";
import { emptyNote, privateRepository, pullKey, settled, type PullRead } from "../lib/live";
import { LiveLanes } from "./LiveLanes";

const POLL_MS = 5_000;
const PULL_MS = 60_000;

/** The lead runner's jobs, read over its local socket only while this view is open. Sends no control message. */
export function LiveView({ slots, useGh, hidePrivate }: { slots: Record<string, Slot>; useGh: boolean; hidePrivate: boolean }) {
  const { hidden } = useAmounts();
  const projects = useMemo(() => Object.values(slots).flatMap((s) => (s.data ? [s.data] : [])), [slots]);
  const [reply, setReply] = useState<RunnerLive | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now() / 1000);

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const read = () => api.runnerLive().then(
      (r) => { if (live) { setReply(r); setError(null); } },
      (e) => { if (live) { setReply(null); setError(e instanceof Error ? e.message : String(e)); } },
    ).finally(() => { if (live) { setNow(Date.now() / 1000); timer = setTimeout(read, POLL_MS); } });
    read();
    return () => { live = false; clearTimeout(timer); };
  }, []);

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
      timer = setTimeout(read, PULL_MS);
    };
    read();
    return () => { live = false; clearTimeout(timer); };
  }, [useGh, wanted]);

  const note = reply && emptyNote(reply);
  const lanes = jobs.map((job) => {
    const key = pullKey(job);
    return { job, masked: hidePrivate && privateRepository(job.job.repository, projects), pull: useGh && key ? pulls[key] : undefined };
  });

  return (
    <div className="orgview">
      <div className="toolbar">
        <h2 className="h2">Live</h2>
        {reply?.type === "live" && <span className="muted small">{reply.running} running{reply.truncated && " · older jobs are not shown"}</span>}
      </div>
      <p className="muted small">Read from the lead runner on this computer. Stop and pause controls are not here yet.</p>
      {error && <p className="small">⚠ {error}</p>}
      {!reply && !error && <div className="empty">Asking the runner…</div>}
      {note ? <div className="empty">{note}</div> : <LiveLanes lanes={lanes} now={now} useGh={useGh} hideAmounts={hidden} />}
    </div>
  );
}
