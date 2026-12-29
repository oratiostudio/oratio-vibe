/** Decisions and risks that a connected AI tool proposed over MCP, for the owner to confirm (docs/specs/companion.md, section 14). */
import { localDay } from "./record";

export interface Proposal {
  id: string; /** The main folder of its repository. */ project: string; name: string; kind: "decision" | "risk";
  text: string; /** The proposed answer or mitigation. */ answer: string | null; /** Seconds since 1970. */ created: number;
}

/** Says that one was discarded, so that Home counts again. */
export const PROPOSALS_CHANGED = "oratio:proposals-changed";

/** As in the files that New project creates (`project_draft.rs`). */
const COLUMNS = { decision: ["ID", "Date", "Question", "Decision", "By", "Status"], risk: ["ID", "Date", "Risk", "Mitigation", "Owner", "Status"] };
export const FILE_OF = { decision: "DECISIONS.md", risk: "RISKS.md" };

/** A text that stays inside its cell: on one line, every backslash and then every pipe escaped, so that no pipe ends the cell, and nothing that begins HTML. */
export const cell = (s: string): string =>
  s.replace(/[\p{Cc}\p{Zl}\p{Zp}\s]+/gu, " ").trim().replace(/<(?=[a-z/!?])/gi, "< ").replace(/\\/g, "\\\\").replace(/\|/g, "\\|");

const row = (cells: string[]) => `| ${cells.join(" | ")} |`;
/** The heading that a table for the row needs. */
export const headingOf = (kind: Proposal["kind"]): string => `${row(COLUMNS[kind])}\n${row(COLUMNS[kind].map(() => "---"))}`;

/** The row as the owner puts it into their file, without an id, which is theirs to give. Doing so is what decides: the day and "owner" are of the copy, as when a decision is answered in the app. */
export const proposalRow = (p: Proposal, today = new Date()): string =>
  row(["", localDay(today), cell(p.text), cell(p.answer ?? ""), ...(p.kind === "decision" ? ["owner", "Decided"] : ["", "open"])]);

/** One line for Home. The names are those of projects, so they are hidden with Hide private. */
export function proposedText(all: Proposal[], hide: boolean): string {
  const n = all.length, of = [...new Set(all.map((p) => p.name))];
  const where = hide ? "" : ` in ${of.slice(0, 3).join(", ")}${of.length > 3 ? " and more" : ""}`;
  return `${n} proposed ${n === 1 ? "decision or risk waits" : "decisions and risks wait"} for you${where}`;
}
