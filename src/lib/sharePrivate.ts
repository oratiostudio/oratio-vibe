/** The "share private items" switch (spec 8.3): per repository, off until the owner turns it on, and only about item text. */
import type { Visibility } from "./types";
export type { Visibility };

export const SHARE_LABEL = "Share this repository's item text with AI tools (MCP), the command line and exports";

/** Plain-language caption: what the switch does for this repository and what it never changes. */
export function shareCaption(vis: Visibility, on: boolean): string {
  if (vis === "public") return "This repository is public, so its item text is already included. The switch changes nothing here.";
  const what = vis === "unknown" ? "This repository's visibility is not known, so it is treated as private. "
    : vis === "internal" ? "This repository is internal, so it is treated as private. " : "This repository is private. ";
  return what + (on
    ? "On: the calling program, and so its model provider, receives the text of its task list rows, headings, pull request titles and run log item names. Counts, row ids, hashes, priority and file:line are always included."
    : "Off (the default): MCP, the command line and exports give only counts, row ids, hashes, priority and file:line, not item text. Cost figures have their own switch.");
}

/** True only when the project folder is in the list. A failed read means off. */
export function isShared(list: string[] | null | undefined, projectPath: string): boolean {
  return Array.isArray(list) && list.includes(projectPath);
}
