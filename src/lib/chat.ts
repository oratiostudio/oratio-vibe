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
