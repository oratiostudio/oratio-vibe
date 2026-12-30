import { useEffect, useState, type ReactNode } from "react";
import { Label } from "@primer/react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { partViews, reachText, type BriefPage } from "../lib/brief";
import { visibilityOf } from "../lib/org";
import { useShareChanges } from "../lib/sharePrivate";
import type { Project } from "../lib/types";
import { NotForEdit, type Editing } from "./EditItems";
import { SharePrivateSwitch } from "./SharePrivate";

/** Define, Brief: what a coding agent is told about the project, where it was read, and whether agents get it. */
export function BriefView({ p, useGh, masked, edit }: { p: Project; useGh: boolean; masked: boolean; /** While "Edit items" is on. */ edit?: Editing }) {
  const [page, setPage] = useState<BriefPage | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const share = useShareChanges();
  // the scan does not hold the document, so a save alone may bring no new project
  const [saves, setSaves] = useState(0);
  useEffect(() => {
    let live = true;
    api.brief(p, useGh).then((b) => { if (live) { setPage(b); setErr(null); } }, (e) => { if (live) { setPage(null); setErr(String((e as Error)?.message ?? e)); } });
    return () => { live = false; };
  }, [p, useGh, share, saves]);
  return (
    <section className="panel" aria-label="Project brief">
      <div className="ph"><h2>Project brief</h2></div>
      <p className="pnote">Read from the project's own files. A coding agent gets it with every hand-off, in the prompt when you start an item, a worktree or Plan next, and when it asks over MCP. To change it, change the files. With Edit items on, on the board, what it will not do can be changed here, and the goals under Goals.</p>
      {err !== null && <p className="pnote" role="alert">The brief could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {!page && err === null && <p className="pnote" role="status">Reading…</p>}
      {page && <BriefBody page={page} masked={masked} remote={!!p.remoteOnly} notForEdit={edit && <NotForEdit p={p} edit={{ ...edit, onSaved: () => { edit.onSaved(); setSaves((n) => n + 1); } }} />} />}
      {!p.remoteOnly && <SharePrivateSwitch projectPath={p.path} visibility={visibilityOf(p)} />}
    </section>
  );
}

/** Plain elements only, so it renders in a test. `notForEdit`: changes what it will not do. */
export function BriefBody({ page: { brief, open }, masked, remote = false, notForEdit }: { page: BriefPage; masked: boolean; remote?: boolean; notForEdit?: ReactNode }) {
  return (
    <>
      <p className="pnote" role="status"><Label variant={open ? "success" : "attention"}>{open ? "Shared with agents" : "Withheld from agents"}</Label> {reachText(open)}</p>
      {remote && <p className="pnote">This repository is not checked out here, so its design document was not read.</p>}
      {masked && <p className="pnote">🔒 {UNLOCK} to read the brief. This hides it on this screen only.</p>}
      {brief.unread.length > 0 && <p className="pnote" role="note">⚠ {brief.unread.length === 1 ? "A file is" : `${brief.unread.length} files are`} too long or not text, and {brief.unread.length === 1 ? "was" : "were"} not read{!masked && `: ${brief.unread.join(", ")}`}.</p>}
      <div className="briefparts">
        {partViews(brief, masked).map((v) => (
          <section key={v.id} aria-label={v.label}>
            <h3>{v.label}</h3>
            {v.none && <p className="muted">{v.none}</p>}
            {v.rows.length > 0 && (
              <ul>
                {v.rows.map((r, n) => (
                  <li key={n}>
                    <p>{r.id && <span className="muted">{r.id}</span>} {r.text}</p>
                    {r.more.map((m) => <p key={m}>{m}</p>)}
                    {r.where && <p className="muted small"><code>{r.where}</code></p>}
                  </li>
                ))}
              </ul>
            )}
            {v.left && <p className="muted small">{v.left}</p>}
            {v.id === "notFor" && !masked && v.rows.length > 0 && notForEdit}
            {v.id === "goals" && brief.leftOut.unnamed > 0 && <p className="muted small">Rows without an id, such as G1, are left out: {brief.leftOut.unnamed}.</p>}
          </section>
        ))}
      </div>
    </>
  );
}
