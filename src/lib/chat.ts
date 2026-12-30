// The chat about one project. What is sent is put together by `chat.rs`; the conversation is held here and saved nowhere.
import type { WaitingAnswer } from "./survey";

export const MAX_MESSAGE = 2000;
export interface ChatTurn { me: boolean; text: string; /** Proposed work items. */ items?: string[]; /** Proposed answers. */ answers?: WaitingAnswer[] }
export interface ChatReply { text: string; items: string[]; answers: WaitingAnswer[] }

/** What goes back with the next message: the proposals are said again as text, so the AI knows what it proposed. */
export const sentTurns = (turns: ChatTurn[]): { me: boolean; text: string }[] =>
  turns.map((t) => ({ me: t.me, text: [t.text, ...(t.items ?? []).map((i) => `(proposed item: ${i})`), ...(t.answers ?? []).map((a) => `(proposed answer: ${a.question} = ${a.choice}, because ${a.why})`)].join("\n").trim() }));

/** The projects a message from Home is about: checked out, and turned on on their own page. */
export const homeChatProjects = <P extends { path: string; remoteOnly?: boolean }>(projects: P[], on: string[]): P[] =>
  projects.filter((p) => !p.remoteOnly && on.includes(p.path));
/** As `chat.rs`: the most projects one message covers. */
export const MAX_HOME_PROJECTS = 20;

/** One conversation, held by the page that outlives the box, so a message on its way is not lost. */
export interface Talking { turns: ChatTurn[]; text: string; busy: boolean; error: string | null; /** The projects whose facts it drew on. */ about: string[] }
export const NEW_TALK: Talking = { turns: [], text: "", busy: false, error: null, about: [] };

/** A conversation that drew on a project no longer covered starts again, so its facts are not sent once more. */
export const forget = (t: Talking, about: string[]): Talking => (t.turns.length && t.about.some((p) => !about.includes(p)) ? { ...t, turns: [], about: [], error: null } : t);
export const sending = (t: Talking, said: string, about: string[]): Talking => ({ turns: [...t.turns, { me: true, text: said }], text: "", busy: true, error: null, about: [...new Set([...t.about, ...about])] });
/** `sent` is the conversation that was asked; an answer to one that was dropped is dropped too. */
export const answered = (t: Talking, sent: ChatTurn[], reply: ChatReply): Talking => ({ ...t, busy: false, turns: t.turns === sent ? [...sent, { me: false, ...reply }] : t.turns });
export const failed = (t: Talking, sent: ChatTurn[], error: string): Talking =>
  t.turns === sent ? { ...t, busy: false, error, text: t.text || sent[sent.length - 1].text, turns: sent.slice(0, -1) } : { ...t, busy: false };

/** The panel's conversations, one for each project, held by the app so they outlive a page. */
export type Talks = Record<string, Talking>;
export const talkFor = (talks: Talks, path: string): Talking => talks[path] ?? NEW_TALK;
export const changeTalk = (talks: Talks, path: string, change: (t: Talking) => Talking): Talks => ({ ...talks, [path]: change(talkFor(talks, path)) });
/** A project's chat turned off takes its conversation, and Home's where that drew on it. */
export const turnedOff = (talks: Talks, home: Talking, path: string): { talks: Talks; home: Talking } => {
  const { [path]: _, ...rest } = talks;
  return { talks: rest, home: home.about.includes(path) ? NEW_TALK : home };
};

/** Below this width the panel would cover the page, so it waits to be opened. */
export const DOCK_WIDTH = 1100;
/** What the owner last chose; until then the panel is open on a project's page where there is room. */
export const dockOpen = (chosen: boolean | null, projectPage: boolean, width: number): boolean => chosen ?? (projectPage && width >= DOCK_WIDTH);
