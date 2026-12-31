import { Button, IconButton } from "@primer/react";
import { ChevronDownIcon, ChevronUpIcon, CommentDiscussionIcon } from "@primer/octicons-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { answered, failed, forget, homeChatProjects, isSendKey, MAX_HOME_PROJECTS, MAX_MESSAGE, sending, sentTurns, type ChatReply, type ChatTurn, type Talking } from "../lib/chat";
import type { WaitingAnswer } from "../lib/survey";
import type { Project } from "../lib/types";
import { GrowText } from "./ui";

const message = (e: unknown) => String((e as Error)?.message ?? e);

export type Talk = [Talking, (change: (t: Talking) => Talking) => void];

/** The conversation and the box to type in. */
function Box({ talk: [state, change], about, ask, placeholder, onItems, onAnswers, children }: {
  talk: Talk; /** The projects a message covers. */ about: string[]; ask: (turns: ReturnType<typeof sentTurns>) => Promise<ChatReply>; placeholder: string;
  onItems?: (items: string[]) => void; onAnswers?: (a: WaitingAnswer[]) => void; children?: ReactNode;
}) {
  const { turns, text, busy, error } = state;
  const log = useRef<HTMLDivElement>(null);
  // the newest message is in view
  useEffect(() => { const el = log.current; if (el) el.scrollTop = el.scrollHeight; }, [turns]);
  const send = () => {
    const said = text.trim();
    if (!said || busy || said.length > MAX_MESSAGE) return;
    const next = sending(forget(state, about), said, about);
    change(() => next);
    ask(sentTurns(next.turns)).then(
      (r) => change((t) => answered(t, next.turns, r)),
      (e) => change((t) => failed(t, next.turns, message(e))),
    );
  };
  return (
    <>
      {turns.length > 0 && <div ref={log} className="chatlog" tabIndex={0}><ChatLog turns={turns} onItems={onItems} onAnswers={onAnswers} /></div>}
      <form className="chatform" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <GrowText aria-label="Your message" placeholder={`${placeholder} Never put a password or key here.`} value={text} onText={(v) => change((t) => ({ ...t, text: v }))}
          onKeyDown={(e) => { if (isSendKey(e)) { e.preventDefault(); send(); } }} />
        <Button className="chatsend" type="submit" title="Send with ⌘ Enter, or Ctrl Enter on Windows and Linux" variant="primary" disabled={busy || !text.trim() || text.length > MAX_MESSAGE}>{busy ? "Waiting…" : "Send"}</Button>
      </form>
      {text.length > MAX_MESSAGE && <p className="small" role="alert">⚠ At most {MAX_MESSAGE} characters.</p>}
      {error && <p role="alert">⚠ {error}</p>}
      <details className="chatsent">
        <summary>What is sent</summary>
        {children}
      </details>
    </>
  );
}

/** The panel docked beside the page. The arrow folds it to its title. */
function Frame({ title, children }: { title: string; children: ReactNode }) {
  const [folded, setFolded] = useState(false);
  const inside = (
    <>
      <div className="ph chathead">
        <CommentDiscussionIcon />
        <h2>{title}</h2>
        <IconButton icon={folded ? ChevronDownIcon : ChevronUpIcon} aria-label={folded ? "Show the chat" : "Hide the chat"} aria-expanded={!folded} variant="invisible" onClick={() => setFolded(!folded)} />
      </div>
      {!folded && <div className="chatbody">{children}</div>}
    </>
  );
  return <aside className={folded ? "chatdock folded" : "chatdock"} aria-label={title}>{inside}</aside>;
}

/** Ask about one project, in the panel beside its page. Off until turned on here. A proposal only opens the preview that would save it. */
export function ProjectChat({ p, hidden, talk, onItems, onAnswers, onOff }: {
  p: Project; /** Hide private, or not checked out. */ hidden?: boolean; talk: Talk; /** The owner turned this project's chat off. */ onOff?: (path: string) => void;
  /** Opens "Add items" with these; absent while "Edit items" is off. */ onItems?: (items: string[]) => void;
  /** Opens the questions filled in with these. */ onAnswers: (a: WaitingAnswer[]) => void;
}) {
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [facts, setFacts] = useState<string | null>(null);
  const fail = (e: unknown) => setError(message(e));
  useEffect(() => { api.chatOn(p.path).then(setOn, fail); }, [p.path]);
  const allow = (v: boolean) => { setError(null); api.allowChat(p.path, v).then(() => { setOn(v); if (!v) onOff?.(p.path); }, fail); };
  if (hidden) return null;
  const toggle = (
    <label className="small">
      <input type="checkbox" checked={!!on} disabled={on === null} onChange={(e) => allow(e.target.checked)} />{" "}
      Let Claude Code answer questions about this project
    </label>
  );
  const note = (
    <p className="muted small">
      Each message runs Claude Code once, on your account, with no tools and no spending limit. It gets the project&apos;s name, progress, item titles, what is on hold, your survey answers, what is missing and how to fix it, what GitHub last said about its protection, where GitHub lookups are on the last 30 merged pull requests (number, day and title, asked when you send), and this conversation: no code, no file contents, no costs. The conversation is not saved.
    </p>
  );
  return (
    <Frame title={`Ask Claude Code about ${p.name}`}>
      {on ? (
        <Box talk={talk} about={[p.path]} ask={(t) => api.sendChat(p, t)} placeholder="Ask about this project, such as “What should I deal with first?”" onItems={onItems} onAnswers={onAnswers}>
          {toggle}
          {note}
          <div><button type="button" className="linkbtn small" onClick={() => { if (facts === null) api.chatFacts(p).then(setFacts, fail); else setFacts(null); }}>{facts === null ? "Show what is sent about the project" : "Hide what is sent"}</button></div>
          {facts !== null && <pre className="starterbox" tabIndex={0}>{facts}</pre>}
        </Box>
      ) : <>{toggle}{note}</>}
      {error && <p role="alert">⚠ {error}</p>}
    </Frame>
  );
}

/** Which projects Home's chat covers, said before the box, each with its own switch. */
export function ChatPick({ projects, on, onChange }: { projects: Project[]; on: string[]; onChange: (path: string, v: boolean) => void }) {
  const checkouts = projects.filter((p) => !p.remoteOnly).sort((a, b) => a.name.localeCompare(b.name));
  const about = homeChatProjects(checkouts, on);
  return (
    <>
      <p className="small">
        {about.length ? <>Answering about <b>{about.slice(0, MAX_HOME_PROJECTS).map((p) => p.name).join(", ")}</b>.</> : "No project is turned on yet."}
        {about.length > MAX_HOME_PROJECTS && ` ${about.length - MAX_HOME_PROJECTS} more are left out; turn some off to reach them.`}
      </p>
      <details className="small" open={!about.length}>
        <summary>Choose projects ({about.length} of {checkouts.length} on)</summary>
        <ul className="chatpick">
          {checkouts.map((p) => (
            <li key={p.path}><label><input type="checkbox" checked={on.includes(p.path)} onChange={(e) => onChange(p.path, e.target.checked)} /> {p.name}</label></li>
          ))}
        </ul>
      </details>
    </>
  );
}

/** Ask about several projects, on every screen but a project's page: only those the owner turned on, here or on their own page. */
export function HomeChat({ projects, hidden, talk, onOff }: { projects: Project[]; /** Hide private. */ hidden?: boolean; talk: Talk; onOff?: (path: string) => void }) {
  const [on, setOn] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { api.chatList().then(setOn, (e) => setError(message(e))); }, []);
  const allow = (path: string, v: boolean) => {
    setError(null);
    api.allowChat(path, v).then(() => { if (!v) onOff?.(path); return api.chatList(); }).then(setOn, (e) => setError(message(e)));
  };
  const about = homeChatProjects(projects, on ?? []).slice(0, MAX_HOME_PROJECTS);
  const paths = about.map((p) => p.path);
  const [, change] = talk;
  // a project turned off, or out of view, takes the conversation that drew on it with it
  const covered = JSON.stringify(paths);
  useEffect(() => { if (on !== null) change((t) => forget(t, JSON.parse(covered) as string[])); }, [on, covered, change]);
  if (hidden) return null;
  return (
    <Frame title="Ask Claude Code about your projects">
      {on === null ? <p className="muted small">Reading…</p> : <ChatPick projects={projects} on={on} onChange={allow} />}
      {about.length > 0 && (
        <Box talk={talk} about={paths} ask={(t) => api.sendHomeChat(about, t)} placeholder="Ask about your projects, such as “Which one needs me first, and why?”">
          <p className="muted small">
            Each message runs Claude Code once, on your account, with no tools and no spending limit. It gets each project&apos;s name, progress, item titles, what is on hold, your survey answers, what is missing and how to fix it, and what GitHub last said about its protection: no code, file contents or costs.
          </p>
        </Box>
      )}
      {error && <p role="alert">⚠ {error}</p>}
    </Frame>
  );
}

export function ChatLog({ turns, onItems, onAnswers }: { turns: ChatTurn[]; onItems?: (items: string[]) => void; onAnswers?: (a: WaitingAnswer[]) => void }) {
  return (
    <ul className="survey-list" aria-live="polite">
      {turns.map((t, i) => (
        <li key={i}>
          <div className="hbody">
            <span className="htitle">{t.me ? "You" : "Claude Code"}</span>
            <span className="hsub chat-text">{t.text}</span>
            {!!t.items?.length && (
              <>
                <span className="hsub">Proposed items:</span>
                <ul>{t.items.map((x) => <li key={x}>{x}</li>)}</ul>
                {onItems ? <Button onClick={() => onItems(t.items!)}>Preview adding {t.items.length === 1 ? "it" : "them"}</Button> : <span className="hsub muted">To add them, turn on &quot;Edit items&quot; on the Board first.</span>}
              </>
            )}
            {!!t.answers?.length && (
              <>
                <span className="hsub">Proposed answers: {t.answers.map((a) => `${a.question} = ${a.choice}`).join(", ")}</span>
                <Button onClick={() => onAnswers?.(t.answers!)}>Look at them in the questions</Button>
              </>
            )}
          </div>
        </li>
      ))}
    </ul>
  );
}
