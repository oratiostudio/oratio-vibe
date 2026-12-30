import { useState } from "react";
import { Button, Flash } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { incomingText, updatedText, type Incoming } from "../lib/update";
import type { Project } from "../lib/types";

/** Fetches and shows what would come in; a second click moves the branch. Nothing happens without a click. */
export function UpdateButton({ p, masked, onDone }: { p: Project; masked: boolean; onDone: () => void }) {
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
      .then(() => { onDone(); return api.updateLook(p.path); })
      .then((i) => { if (i.count) setShown(i); else setMsg({ ok: true, text: updatedText(0) }); }, failed)
      .finally(() => setBusy(false));
  };
  const apply = (i: Incoming) => {
    setBusy(true);
    api.updateApply(p.path, i.head, i.target)
      .then((n) => { setMsg({ ok: true, text: updatedText(n) }); onDone(); }, failed)
      .finally(() => { setShown(null); setBusy(false); });
  };
  return (
    <div>
      {!shown && <Button onClick={look} disabled={busy}>{busy ? "Working…" : "Pull from GitHub"}</Button>}
      {!shown && <p className="muted small">Git pull: brings the new commits into your files, on the branch checked out here. You see them first, and nothing changes until you confirm. Fast-forward only.</p>}
      {shown && (
        <div role="group" aria-label="Incoming commits">
          <p className="small">{incomingText(shown, masked)}</p>
          {!masked && <ul className="small">{shown.subjects.map((s) => <li key={s}>{s}</li>)}</ul>}
          <Button variant="primary" onClick={() => apply(shown)} disabled={busy}>{busy ? "Pulling…" : "Pull these commits"}</Button>{" "}
          <Button onClick={() => setShown(null)} disabled={busy}>Cancel</Button>
        </div>
      )}
      <div role="status">{msg && <Flash variant={msg.ok ? "success" : "danger"} className="actionflash">{msg.text}</Flash>}</div>
    </div>
  );
}
