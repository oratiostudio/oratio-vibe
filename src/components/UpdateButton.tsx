import { useState } from "react";
import { Button, Flash } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { fetchFailedText, incomingText, shownMessage, UNCHECKED, updatedText, type Incoming } from "../lib/update";
import type { Project } from "../lib/types";

/** Fetches and shows what would come in; a second click moves the branch. Nothing happens without a click. */
export function UpdateButton({ p, masked, onDone, onPulled }: { p: Project; masked: boolean; onDone: () => void; /** For a caller that may not keep the button. */ onPulled?: (text: string) => void }) {
  const [busy, setBusy] = useState(false);
  const [shown, setShown] = useState<Incoming | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  if (!isDesktop || !p.git || p.remoteOnly) return null;
  const failed = (e: unknown) => setMsg({ ok: false, text: String((e as Error)?.message ?? e) });
  const look = () => {
    setBusy(true);
    setMsg(null);
    setShown(null);
    api.fetchProject(p.path)
      .then(() => { onDone(); return api.updateLook(p.path); }, (e) => { throw new Error(fetchFailedText(String((e as Error)?.message ?? e))); })
      .then((i) => { if (i.count) setShown(i); else setMsg({ ok: true, text: updatedText(0) }); }, failed)
      .finally(() => setBusy(false));
  };
  const apply = (i: Incoming) => {
    setBusy(true);
    api.updateApply(p.path, i)
      .then((n) => { if (onPulled) onPulled(updatedText(n)); else setMsg({ ok: true, text: updatedText(n) }); onDone(); }, failed)
      .finally(() => { setShown(null); setBusy(false); });
  };
  return (
    <div>
      {!shown && <Button onClick={look} disabled={busy}>{busy ? "Working…" : "Pull from GitHub"}</Button>}
      {!shown && <p className="muted small">Git pull: brings the new commits into your files, on the branch checked out here. You see them first, and nothing changes until you confirm. Fast-forward only.</p>}
      {shown && <IncomingPreview shown={shown} masked={masked} busy={busy} onPull={() => apply(shown)} onCancel={() => setShown(null)} />}
      <div role="status">{msg && <Flash variant={msg.ok ? "success" : "danger"} className="actionflash">{shownMessage(msg, masked)}</Flash>}</div>
    </div>
  );
}

/** What would come in, with the button that brings it. */
export function IncomingPreview({ shown, masked, busy, onPull, onCancel }: { shown: Incoming; masked: boolean; busy: boolean; onPull: () => void; onCancel: () => void }) {
  return (
    <div role="group" aria-label="Incoming commits">
      <p className="small">{incomingText(shown, masked)}</p>
      {!masked && <ul className="small">{shown.subjects.map((s) => <li key={s}>{s}</li>)}</ul>}
      {shown.agentsUnchecked && <p className="small">⚠ {UNCHECKED}</p>}
      <Button variant="primary" onClick={onPull} disabled={busy}>{busy ? "Pulling…" : "Pull these commits"}</Button>{" "}
      <Button onClick={onCancel} disabled={busy}>Cancel</Button>
    </div>
  );
}
