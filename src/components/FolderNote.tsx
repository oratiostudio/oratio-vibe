import { useEffect, useState } from "react";
import { Flash } from "@primer/react";
import { folderNote } from "../lib/folder";
import type { Project } from "../lib/types";
import { keepPulled, type Pulled } from "../lib/update";
import { UpdateButton } from "./UpdateButton";

/** On a project's page: that its items may be out of date because of the state of its folder. */
export function FolderNote({ p, masked, onUpdated }: { p: Project; masked: boolean; onUpdated?: () => void }) {
  // held here: a pull takes the warning, and the button in it, away
  const [pulled, setPulled] = useState<Pulled | null>(null);
  const behind = p.folder?.behind ?? 0;
  useEffect(() => setPulled((x) => keepPulled(x, behind)), [behind, pulled]);
  const done = pulled ? <Flash variant="success" className="topflash"><span role="status">{pulled.text}</span></Flash> : null;
  const n = folderNote(p, masked);
  if (!n) return done;
  if (!n.outOfDate) return <>{done}<p className="muted small">{n.where} {n.means}</p></>;
  return (
    <>
    {done}
    <Flash variant="warning" className="topflash">
      <b>{n.where}</b> {n.means} <span className="muted small">As of the last fetch.{p.folder!.behind > 0 && " Pull from GitHub brings in what is new on the branch checked out here, when that is a fast-forward."}</span>
      {onUpdated && p.folder!.behind > 0 && p.branch === p.defaultBranch && <UpdateButton key={p.path} p={p} masked={masked} onDone={onUpdated} onPulled={(text) => setPulled({ text, current: false })} />}
    </Flash>
    </>
  );
}

/** Beside the buttons that approve work: only when the rows themselves may be out of date. */
export function FolderCheck({ p, masked }: { p: Project; masked: boolean }) {
  const n = folderNote(p, masked);
  return n?.outOfDate ? <p className="small">⚠ Check the rows before you approve them. {n.where}</p> : null;
}
