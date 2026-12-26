import { branchName } from "./landed";
import type { Project } from "./types";

const names = (files: string[]) => (files.length <= 2 ? files.join(" and ") : `${files[0]} and ${files.length - 1} more files`);

export interface FolderNote {
  /** Where the folder is: the branch, and how far it is behind. */ where: string;
  /** What that means for the items. */ means: string;
  /** Items may be wrong here, not only the code. */ outOfDate: boolean;
}

/** What to say when a project's folder is not what its default branch is. Branch and file names are left out when masked. */
export function folderNote(p: Pick<Project, "branch" | "defaultBranch" | "folder">, masked: boolean): FolderNote | null {
  const f = p.folder;
  if (!f) return null;
  const main = branchName(p.defaultBranch, masked);
  const on = p.branch === p.defaultBranch ? null : !p.branch ? "on no branch" : masked ? "on another branch" : `on ${p.branch}`;
  const behind = f.behind > 0 ? `${f.behind} ${f.behind === 1 ? "commit" : "commits"} behind ${main}` : null;
  const file = (l: string[]) => (masked ? { what: "A file with items", one: true } : { what: names(l), one: l.length === 1 });
  const means: string[] = [];
  if (f.newer.length > 0) {
    const { what, one } = file(f.newer);
    means.push(`${what} ${one ? "is" : "are"} newer there, so finished work can still show as to do here.`);
  }
  if (f.unmerged.length > 0) {
    const { what, one } = file(f.unmerged);
    means.push(`${what} ${one ? "has" : "have"} changes here that ${main} does not have yet, so an item can show as done before it is merged.`);
  }
  if (f.unknown) means.push("Its files could not be compared with what is there, so its items may be out of date.");
  const outOfDate = means.length > 0;
  if (!outOfDate) means.push("The files with its items are the same there.");
  return { where: `This folder is ${[on, behind].filter(Boolean).join(", ")}.`, means: means.join(" "), outOfDate };
}
