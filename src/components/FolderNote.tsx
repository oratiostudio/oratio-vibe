import { Flash } from "@primer/react";
import { folderNote } from "../lib/folder";
import type { Project } from "../lib/types";

/** On a project's page: that its items may be out of date because of the state of its folder. */
export function FolderNote({ p, masked }: { p: Project; masked: boolean }) {
  const n = folderNote(p, masked);
  if (!n) return null;
  if (!n.outOfDate) return <p className="muted small">{n.where} {n.means}</p>;
  return (
    <Flash variant="warning" className="topflash">
      <b>{n.where}</b> {n.means} <span className="muted small">As of the last fetch.{p.folder!.behind > 0 && " The app does not update the folder: do that with git, then press Refresh. Advanced, Branches & PRs can fetch what is new on GitHub."}</span>
    </Flash>
  );
}

/** Beside the buttons that approve work: only when the rows themselves may be out of date. */
export function FolderCheck({ p, masked }: { p: Project; masked: boolean }) {
  const n = folderNote(p, masked);
  return n?.outOfDate ? <p className="small">⚠ Check the rows before you approve them. {n.where}</p> : null;
}
