// The Discovery page: who has which problem, what shows it, and how to try the riskiest assumption (docs/specs/companion.md, section 8).
import { HIDDEN_TEXT } from "./org";

export type DiscoveryPart = "user" | "problem" | "evidence" | "assumption" | "test";
/** `line`: of its heading, null when no heading names the part. `text` null: nothing is written there. */
export interface DiscoveryEntry { part: DiscoveryPart; text: string | null; cut: boolean; line: number | null }
export interface Discovery {
  /** null: the project has no such file. */
  file: string | null; unread: "link" | "tooLong" | "unreadable" | null; parts: DiscoveryEntry[];
}

export const DISCOVERY_PARTS: Record<DiscoveryPart, { label: string; heading: string }> = {
  user: { label: "Target user", heading: "Target user" },
  problem: { label: "Problem", heading: "Problem" },
  evidence: { label: "Evidence", heading: "Evidence" },
  assumption: { label: "Riskiest assumption", heading: "Riskiest assumption" },
  test: { label: "Cheapest way to try it", heading: "Cheapest way to try it" },
};

const WHY_UNREAD = { link: "it is a link, or is reached through one", tooLong: "it is too long", unreadable: "it is not a text file that can be opened" } as const;

export interface DiscoveryCard { id: DiscoveryPart; label: string; text: string | null; /** Why there is no text. */ none: string | null; cut: boolean; where: string }

/** The five parts as they may be shown. Masked, nothing of the file is in them. */
export function discoveryCards(d: Discovery, masked: boolean): DiscoveryCard[] {
  return d.parts.map((e) => {
    const { label, heading } = DISCOVERY_PARTS[e.part];
    const none = e.text !== null ? null
      : d.unread ? "Not read."
      : d.file === null ? "Not written down."
      : e.line === null ? `Not written down: the file has no heading “${heading}”.`
      : "Not written down: there is nothing below its heading.";
    return { id: e.part, label, none, cut: e.cut, text: e.text === null ? null : masked ? HIDDEN_TEXT : e.text, where: masked || e.line === null ? "" : `${d.file}:${e.line}` };
  });
}

/** What is wrong with the file as a whole, or null when it was read. */
export function fileNote(d: Discovery): string | null {
  if (d.unread) return `${d.file} was not read: ${WHY_UNREAD[d.unread]}.`;
  if (d.file === null) return "This project has no DISCOVERY.md or docs/DISCOVERY.md yet. Copy the template below into a new file of that name and fill it in.";
  return null;
}
