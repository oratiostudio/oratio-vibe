/** The "share private items" switch (spec 8.3): per repository, off until the owner turns it on, and only about item text. */
import { useEffect, useState } from "react";
import type { Visibility } from "./types";
export type { Visibility };

export const SHARE_LABEL = "Share this repository's item text with AI tools (MCP), the command line and exports";

/** Plain-language caption: what the switch does for this repository and what it never changes. */
export function shareCaption(vis: Visibility, on: boolean): string {
  if (vis === "public") return "This repository is public, so its item text, its project brief and your guidance notes are already included. The switch changes nothing here, except for the notes of a worktree whose repository is bare or is a submodule: those need it on.";
  const what = vis === "unknown" ? "This repository's visibility is not known, so it is treated as private. "
    : vis === "internal" ? "This repository is internal, so it is treated as private. " : "This repository is private. ";
  return what + (on
    ? "On: the calling program, and so its model provider, receives the text of its task list rows, headings, pull request titles, run log item names, project brief and your guidance notes. The brief and the notes also go into hand-offs and prompts. Counts, row ids, hashes, priority and file:line are always included."
    : "Off (the default): MCP, the command line and exports give only counts, row ids, hashes, priority and file:line, not item text. The project brief and the text of your guidance notes are also left out of hand-offs and prompts, which name the files to read instead. Cost figures have their own switch.");
}

/** True only when the project folder is in the list. A failed read means off. */
export function isShared(list: string[] | null | undefined, projectPath: string): boolean {
  return Array.isArray(list) && list.includes(projectPath);
}

/** Sent when the switch was changed, in this window. */
export const SHARE_CHANGED = "pe-share-changed";

/** A number that is another one after each change of a switch: what shows the text an agent gets reads it again. */
export function useShareChanges(): number {
  const [n, setN] = useState(0);
  useEffect(() => {
    const more = () => setN((x) => x + 1);
    window.addEventListener(SHARE_CHANGED, more);
    return () => window.removeEventListener(SHARE_CHANGED, more);
  }, []);
  return n;
}
