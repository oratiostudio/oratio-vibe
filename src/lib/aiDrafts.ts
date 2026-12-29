/** Projects that a connected AI tool drafted over MCP, for the owner to confirm (docs/specs/guided-start.md, section 7). */
import { emptyAbout, type About } from "./newProject";
import type { Proposal } from "./proposals";
import { isChanged } from "./survey";

export interface Suggested { choice: string | null; text: string | null; names: string[] }
export interface AiDraft {
  id: string; name: string; /** Seconds since 1970. */ created: number; updated: number;
  /** By question of the survey. */ answers: Record<string, Suggested>;
  texts: { purpose?: string; users?: string; notFor?: string }; goals: About["goals"]; items: string[];
  /** The folder of the project that the owner created from it. */ project: string | null;
}
export interface AiDrafts {
  on: boolean; drafts: AiDraft[];
  /** Whether AI tools may propose decisions and risks. */ propose: boolean; /** Those that wait, of every project. */ proposed: Proposal[];
  error: string | null;
}

const DAY = 86_400;
/** Days without a change after which deleting is offered. */
export const OLD_DAYS = 30;
export const isOld = (d: AiDraft, now: number): boolean => now - d.updated >= OLD_DAYS * DAY;

/** Those that wait for the owner: to be made into a project, or with work items to look at. */
export const waiting = (all: AiDraft[]): AiDraft[] => all.filter((d) => !d.project || d.items.length > 0);

/** What the form starts with. */
export const aboutOf = (d: AiDraft): About => ({ name: d.name, purpose: d.texts.purpose ?? "", users: d.texts.users ?? "", notFor: d.texts.notFor ?? "", goals: d.goals.length ? d.goals.map((g) => ({ ...g })) : emptyAbout().goals });

/** What an AI wrote for the form. */
export const wroteAbout = (d: AiDraft): boolean => Object.keys(d.texts).length + d.goals.length > 0;

/** Whether the owner saves what an AI suggested as it was. */
export const asSuggested = (hint: Suggested | undefined, pick: string | null, text: string, names: string): boolean => !!hint && !isChanged({ ...hint, at: "" }, pick, text, names);

/** After the files were created: mark the draft as used. What went wrong with that, if anything; the files are there either way. */
export async function markUsed(idea: AiDraft | undefined, failed: string | null | undefined, project: string, link: (id: string, project: string) => Promise<void>): Promise<string | null> {
  if (!idea || failed) return null;
  return link(idea.id, project).then(() => null, (e) => String((e as Error)?.message ?? e));
}

export function draftText(d: AiDraft): string {
  const answers = Object.keys(d.answers).length, texts = Object.keys(d.texts).length + (d.goals.length ? 1 : 0), items = d.items.length;
  const n = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;
  if (d.project) return items ? `${n(items, "work item", "work items")} suggested for the project you created.` : "You created this project. No work items are suggested yet.";
  if (!answers && !texts) return "Only a name so far.";
  return `Suggested: ${[answers && n(answers, "answer", "answers"), texts && n(texts, "text about the project", "texts about the project")].filter(Boolean).join(" and ")}.`;
}

export const waitingText = (all: AiDraft[], hide: boolean): string => {
  const n = waiting(all);
  const names = hide ? "" : `: ${n.slice(0, 3).map((d) => d.name).join(", ")}${n.length > 3 ? " and more" : ""}`;
  return `${n.length} project ${n.length === 1 ? "draft" : "drafts"} from an AI tool ${n.length === 1 ? "waits" : "wait"} for you${names}`;
};
