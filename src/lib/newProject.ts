/** A new project's first files (docs/specs/guided-start.md, section 5). */
import type { Project } from "./types";

export interface About { name: string; purpose: string; users: string; notFor: string; goals: { text: string; check: string }[] }
/** A folder the owner chose. `project` is null while it is not the root of a Git checkout; `inside` is the repository it is a part of. */
export interface Folder { path: string; name: string; project: Project | null; inside: string | null; /** Whether the app shows it: it is under "Folder to scan". */ listed: boolean }
/** `there`: the file of the project that already does this, so nothing is written. */
export interface FileDraft { path: string; text: string; there: string | null }
export interface Draft { files: FileDraft[]; digest: string }
export interface Created { created: string[]; error: string | null; notNoted: string | null }

export const MAX_GOALS = 10;
export const MAX_TEXT = 1000;
export const MAX_LINE = 300;
export const MAX_NAME = 80;

export const emptyAbout = (name = ""): About => ({ name, purpose: "", users: "", notFor: "", goals: [{ text: "", check: "" }] });

/** Whether the owner wrote something that closing would lose. */
export const wrote = (a: About, name: string): boolean =>
  a.name !== name || [a.purpose, a.users, a.notFor, ...a.goals.flatMap((g) => [g.text, g.check])].some((t) => t.trim() !== "");

/** What still has to be filled in, in words. */
export function missing(a: About): string[] {
  const goals = a.goals.some((g) => !g.text.trim() || !g.check.trim());
  return [
    !a.name.trim() && "the name", !a.purpose.trim() && "what it is for", !a.users.trim() && "who uses it", !a.notFor.trim() && "what it will not do",
    goals && "a goal or its check",
  ].filter((x): x is string => !!x);
}

export const newFiles = (d: Draft): FileDraft[] => d.files.filter((f) => !f.there);

/** What the app cannot do for the owner, in order. `command`: to run in the project's folder. */
export function nextSteps(created: string[], p: Pick<Project, "remote">, documents: boolean, listed: boolean): { text: string; command?: string }[] {
  return [
    ...(created.length ? [{ text: "Save the new files in Git.", command: `git add ${created.join(" ")}\ngit commit -m "Start the project"` }] : []),
    ...(p.remote ? [{ text: "Send them to GitHub.", command: "git push -u origin HEAD" }] : [{ text: "Create an empty repository on GitHub, then follow the steps it shows for an existing repository." }]),
    { text: "Protect the default branch. The project's Safety tab, under Guardrails, says how and checks it." },
    ...(documents ? [] : [{ text: "With the first code, add a check that runs the tests on every pull request." }]),
    { text: listed ? "Open the project and look at Safety, Readiness. It shows what is still missing." : "To see the project here, enter a folder that holds it in \"Folder to scan\" and press Scan. Then its Safety tab, under Readiness, shows what is still missing." },
  ];
}
