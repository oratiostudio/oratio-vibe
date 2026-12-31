/** What a project under way lacks, sorted by who can put it right (docs/specs/guided-start.md, section 6). */
import { QUESTIONS } from "./guardrails";
import { ENV_OPEN, type Step } from "./newProject";
import { NEED_QUESTIONS, needsOf, type Need } from "./readiness";
import type { Project } from "./types";

export interface GapFile { path: string; /** The question it answers. */ ask: string }
export interface Gaps {
  /** Files the app can draft. */ files: GapFile[];
  /** What only the owner can do, with the steps. `github`: it is a setting there. */ owner: { id: string; ask: string; steps: string[]; github: boolean }[];
  /** Work for an agent. */ rows: string[];
  /** Required, and the app could not tell: it holds back new items all the same. */ unsure: { id: string; ask: string; detail: string }[];
}

/** The files that say what the owner answered. As `FROM_ANSWERS` in `project_draft.rs`. */
const FROM_ANSWERS = ["docs/DESIGN.md", "DECISIONS.md", "AGENTS.md"];
export const needsAnswers = (files: string[]): boolean => files.some((f) => FROM_ANSWERS.includes(f));

const SETTINGS: Record<string, string[]> = { protected: ["protected"], alerts: ["secretScanning", "pushProtection", "dependencyAlerts"] };
const OWNER = ["protected", "alerts", "tools", "licence"];

/** `lacking`: the files that the app can draft and that are not there. Files, settings and rows are only for what was seen to be missing; a required need that is "not checked" is listed apart. */
export function gapsOf(all: Need[], lacking: string[]): Gaps {
  const gone = [...needsOf(all, true), ...needsOf(all, false)].filter((n) => n.state === "missing").map((n) => ({ n, q: NEED_QUESTIONS[n.id] }));
  const drafted = (file?: string) => !!file && lacking.includes(file);
  return {
    files: [
      ...gone.filter(({ q }) => drafted(q.file)).map(({ q }) => ({ path: q.file!, ask: q.ask })),
      ...(lacking.includes("ROADMAP.md") ? [{ path: "ROADMAP.md", ask: "Is there a list of the work?" }] : []),
    ],
    owner: gone.filter(({ n }) => OWNER.includes(n.id)).map(({ n, q }) => ({ id: n.id, ask: q.ask, steps: SETTINGS[n.id]?.map((s) => QUESTIONS[s].steps) ?? [q.fix], github: n.id in SETTINGS })),
    // a file with secrets that Git keeps needs more than a .gitignore
    rows: gone.filter(({ n, q }) => q.row && (!drafted(q.file) || (n.id === "secrets" && n.found.length > 0))).map(({ q }) => q.row!),
    unsure: needsOf(all, true).filter((n) => n.state === "notChecked").map((n) => ({ id: n.id, ask: NEED_QUESTIONS[n.id].ask, detail: n.detail })),
  };
}

export const hasGaps = (g: Gaps): boolean => g.files.length + g.owner.length + g.rows.length + g.unsure.length > 0;

/** As lines for a roadmap that is a checklist. */
export const rowsText = (rows: string[]): string => rows.map((r) => `- [ ] ${r}`).join("\n");

/** What is left after the files were created. */
export function addedSteps(created: string[], p: Pick<Project, "remote" | "head">, envOpen: boolean): Step[] {
  // only these, whatever else is staged
  const files = created.join(" "), save = `git add ${files} &&\ngit commit -m "Add project files" -- ${files}`;
  return [
    ...(envOpen ? [{ ...ENV_OPEN, text: `${ENV_OPEN.text} Commit this change on its own: the commit of the new files does not include it.` }] : []),
    ...(created.length ? [p.remote && p.head
      ? { text: "Save the new files on a branch of their own, which starts from where you are now, and send it to GitHub. Then open a pull request. If a branch project-files is still there from before, nothing happens: use another name.", command: `git switch -c project-files &&\n${save} &&\ngit push -u origin HEAD` }
      // without a first commit there is no branch to open a pull request against
      : p.remote ? { text: "Save the new files in Git and send them to GitHub.", command: `${save} &&\ngit push -u origin HEAD` }
      : { text: "Save the new files in Git.", command: save }] : []),
    ...(created.includes("AGENTS.md") ? [{ text: "Write in AGENTS.md how to build and test, or let an agent do it: the file says that this is still open." }] : []),
    ...(created.includes("RISKS.md") ? [{ text: "Write the first risk in RISKS.md. The file starts empty." }] : []),
    { text: "Look at the list again: it shows what is still missing." },
  ];
}
