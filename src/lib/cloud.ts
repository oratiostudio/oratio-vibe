// Work that goes on elsewhere, such as a cloud agent's, as far as open draft pull requests show it.
import type { Graph } from "./graph";
import type { Item, Pr, Project } from "./types";

const BOT = /dependabot|renovate/i; // routine bump PRs are not "work in flight"

/** The drafts that somebody works on. */
export const draftPulls = (p: Pick<Project, "prs">): Pr[] => p.prs.filter((x) => x.isDraft && !BOT.test(x.author) && !BOT.test(x.branch));

/** The most branches a scan lists (`MAX_BRANCHES` in scan.rs). */
const MOST_BRANCHES = 60;

/** No branch here is its branch: it is worked on in the cloud, on another computer or in the lead runner's own clone. Not said of a list that may be cut. */
export const isAway = (p: Pick<Project, "branches">, x: Pr): boolean => !!x.fork || (p.branches.length < MOST_BRANCHES && !p.branches.some((b) => b.name === x.branch));

/** The items that the graph tied each pull request to. `p` is the scan the graph was made from. */
export function tiedItems(p: Pick<Project, "items">, g: Graph): Map<number, Item[]> {
  const at = new Map(p.items.map((i) => [i.id, i]));
  const out = new Map<number, Item[]>();
  for (const piece of g.pieces) {
    const item = piece.itemId === null ? undefined : at.get(piece.itemId);
    if (!item) continue;
    for (const s of piece.signs) if (s.from === "pull") out.set(s.number, [...(out.get(s.number) ?? []), item]);
  }
  return out;
}

export interface Fetched { moved: number; added: number; /** Runner branches that are gone on GitHub. */ gone: number }

const branches = (n: number) => `${n} ${n === 1 ? "branch" : "branches"}`;

export function fetchedText(f: Fetched): string {
  const said = [f.moved > 0 && `${branches(f.moved)} moved`, f.added > 0 && `${branches(f.added)} new here`, f.gone > 0 && `${f.gone} runner ${f.gone === 1 ? "branch" : "branches"} gone`].filter(Boolean);
  return said.length ? `Fetched: ${said.join(", ")}. Your own branches and files are as they were.` : "Fetched: nothing new on GitHub.";
}
