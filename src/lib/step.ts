// What the step panel says: what repeats at a step and what stops it, which tool does the work, and with which model.
import { tokenText } from "./live";
import { PLACE_WORDS, signLine, STEPS, type Piece, type Place, type Sign } from "./graph";
import { MASK } from "./amounts";
import type { JobLimits, LiveJob, Project, RunnerLive } from "./types";

type StepId = (typeof STEPS)[number]["id"];

export interface Fact { loop: string; tool: string; model: string }

const NO_AGENT = "None: no agent works at this step.";
/** The runner sets a job back to building when a check or a review asks for more. */
const FURTHER_TURN = "A further turn on an open pull request. If it fails, the job needs your decision. A job gets at most four further turns in all.";
const NOT_KEPT = "Not known: the runner did not keep it for this job.";
const NONE_RAN = "None: no agent has run for this job.";
const PANEL_SAYS = "The panel of a job says which one ran.";
/** agent-roles.md, AR2: the owner starts the loop these limits belong to. */
export const ONLY_WHILE_RUN = "This happens only while project-runner run runs. The app never starts it.";
/** A step without an agent has neither tool nor model to know. */
const agentless = (at: Place): boolean => at === "approve" || at === "merge";

/** The limits of a job when runner.json names no others. */
const usual = (hidden: boolean): string => `Unless runner.json says otherwise they are ${hidden ? MASK : "2,000,000"} tokens, 100 turns and 60 minutes, and there is one on cost.`;

/** The runner's fixed rules, as docs/specs/lead-runner.md has them (4.3 and 5.1). */
function runnerLoop(at: Place): string {
  const most = "A job gets at most four further turns in all.";
  switch (at) {
    case "approve": return "Nothing repeats. The job stays queued until project-runner run takes it up.";
    case "build": return "One attempt, and a second one if the first fails. After that it needs your decision. So does a job that reaches a limit. The limits cover all its attempts and turns.";
    case "pullOpen":
    case "checks": return `Each pushed version whose required check fails gets one further turn. A turn that changes nothing needs your decision. ${most}`;
    case "review": return `A review comment starts a further turn, only when it is from an account that runner.json names. ${most}`;
    case "merge": return "Nothing repeats. The next job in this repository waits until the default branch is green.";
  }
}

export const runnerFacts = (at: Place, hidden: boolean): Fact => ({
  loop: at === "build" ? `${runnerLoop(at)} ${usual(hidden)}` : runnerLoop(at),
  tool: agentless(at) ? NO_AGENT : PANEL_SAYS,
  model: agentless(at) ? NO_AGENT : PANEL_SAYS,
});

/** `prompt`: the project has a lead prompt file. */
export function sessionFacts(at: Place, prompt: boolean, model = "The panel of a session says which, once you allow reading its usage log."): Fact {
  const loop = prompt ? "Set by the dev-lead prompt, when the session was started with it." : "Not known: this project has no dev-lead prompt.";
  if (at === "approve") return { loop: "Nothing repeats. Work starts when you approve it under Hand to agent, or start a session yourself.", tool: NO_AGENT, model: NO_AGENT };
  return { loop, tool: "Claude Code", model };
}

/** The model of each session by its process id: null when its log names none. A session not in it is still being asked. "off": the owner did not
 *  allow reading this project's usage logs. */
export type SessionModels = "off" | Record<number, string | null>;
export function sessionModelText(models: SessionModels, pid: number): string {
  if (models === "off") return "Not known: the app may not read this project's usage logs. You can allow it under Cost.";
  if (!(pid in models)) return "Asking its usage log…";
  return models[pid] ?? "Not known: its usage log could not be read, or names none.";
}

/** What the runner said about its jobs, `undefined` while it is being asked, `null` when it could not be. */
export type Reports = RunnerLive | null | undefined;

/** The adapters of the runner, by their names in its records. */
const TOOLS: Record<string, string> = { "claude-code": "Claude Code", codex: "Codex", acp: "An agent over ACP" };

/** What a job used of its limits, without the one on cost. */
function usedText({ used: u }: LiveJob, most: JobLimits | null | undefined, hidden: boolean): string {
  if (!u || !most) return "";
  if (!u.attempts) return "No attempt yet.";
  const n = (v: number) => v.toLocaleString("en-US");
  const attempt = u.attempts > most.attempts ? `Attempt ${u.attempts}: you queued it again after the ${most.attempts} it gets by itself.` : `Attempt ${u.attempts} of ${most.attempts}.`;
  const further = u.furtherTurns ? ` Further turns: ${u.furtherTurns} of ${most.furtherTurns}.` : "";
  const tokens = hidden ? MASK : `${n(u.tokens)} of ${n(most.tokens)}`;
  return `${attempt}${further} Used so far: ${tokens} tokens, ${n(u.turns)} of ${n(most.turns)} turns, ${n(Math.floor(u.seconds / 60))} of ${n(most.minutes)} minutes.`;
}

/** What the runner kept of a job, and what its agent reported. `used` is empty when it is not known. */
export function reported(live: Reports, id: number, hidden: boolean): { tool: string; model: string; tokens: string; used: string } {
  const all = (t: string) => ({ tool: t, model: t, tokens: t, used: "" });
  if (live === undefined) return all("Asking the runner…");
  if (live === null || live.type !== "live") return all("Not known: the runner's report could not be read.");
  const j = live.jobs.find((x) => x.job.id === id);
  // it answers with the jobs that matter most
  if (!j) return all("Not known: this job is not in the runner's answer.");
  const used = usedText(j, live.limits, hidden);
  if (j.used?.attempts === 0) return { ...all(NONE_RAN), used };
  const model = j.model ?? j.feed?.model;
  return {
    tool: j.tool ? TOOLS[j.tool] ?? j.tool : NOT_KEPT,
    model: model ?? (j.feed ? "Not known: its agent did not name it." : "Not known: there is no report from its agent."),
    tokens: j.feed ? tokenText(j.feed.tokens, hidden) : "Not known: there is no report from its agent.",
    used,
  };
}

/** What a stopped job waits for. */
function goesOn(s: Extract<Sign, { from: "job" }>): string {
  if (s.stoppedAt === "merged") return "It is done when the default branch and the required checks of its pull request are green.";
  if (s.pr !== null) return "It goes on when its pull request is merged. Once that is closed, you can queue it again.";
  if (s.state === "failed") return "The runner tries it again while it has an attempt left. After that, it goes on only when you queue it again.";
  return "It goes on only when you queue it again.";
}

/** What repeats for a job, and what it used of its limits. */
function jobLoop(s: Extract<Sign, { from: "job" }>, used: string, hidden: boolean): string {
  const stopped = !s.place || s.stoppedAt;
  const rule = !s.place ? "Stopped. The runner does not say at which step." : s.stoppedAt ? `Stopped at ${PLACE_WORDS[s.place]}. ${goesOn(s)}` : s.place === "build" && s.pr !== null ? FURTHER_TURN : runnerLoop(s.place);
  return [rule, used || (!stopped && s.place === "build" && s.pr === null ? usual(hidden) : "")].filter(Boolean).join(" ");
}

const BY: Record<NonNullable<Sign["by"]>, string> = {
  number: "The item cites the pull request's number.",
  title: "The pull request's title holds the item's id.",
  branch: "The branch's name holds the item's id.",
  words: "The branch is named with the item's words, so this can be wrong.",
};

/** How the app ties this work to its item. Each way once. */
export const tiedBy = (x: Piece): string[] =>
  x.itemId === null ? ["It could not be tied to an item."] : [...new Set(x.signs.flatMap((s) => (s.by ? [BY[s.by]] : [])))];

export const placeText = (at: Place | null): string =>
  at === null ? "Step not known" : at === "pullOpen" ? "Between Build and Checks: the pull request is open, its checks are not known" : PLACE_WORDS[at];

export interface Worker { key: string; title: string; facts: Fact; tokens: string | null }

/** A job that waits in the queue for its second attempt has a first one to show. */
const ranBefore = (live: Reports, id: number): boolean =>
  live?.type === "live" && (live.jobs.find((x) => x.job.id === id)?.used?.attempts ?? 0) > 0;

/** Who works on a piece, with what is known of each. */
export function workersOf(x: Piece, p: Pick<Project, "leadPrompt">, live: Reports, masked: boolean, hidden: boolean, models: SessionModels = "off"): Worker[] {
  return x.signs.flatMap((s, n): Worker[] => {
    if (s.from !== "job" && s.from !== "session") return [];
    const l = signLine(s, x.place, masked);
    const title = `${l.what}: ${l.word}`;
    if (s.from === "session") return [{ key: `s${s.pid}-${n}`, title, facts: sessionFacts(x.place ?? "build", !!p.leadPrompt, sessionModelText(models, s.pid)), tokens: null }];
    if (s.place === "approve" && !s.stoppedAt && !ranBefore(live, s.id)) return [{ key: `j${s.id}`, title, facts: runnerFacts(s.place, hidden), tokens: null }];
    // no agent works on a merged job either, but one did
    const { tool, model, tokens, used } = reported(live, s.id, hidden);
    return [{ key: `j${s.id}`, title, facts: { loop: jobLoop(s, used, hidden), tool, model }, tokens }];
  });
}

export const stepOf = (id: StepId) => STEPS.find((s) => s.id === id)!;
export type { StepId };
