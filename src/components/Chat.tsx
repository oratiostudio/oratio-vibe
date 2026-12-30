import { Button } from "@primer/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { answered, failed, forget, homeChatProjects, MAX_HOME_PROJECTS, MAX_MESSAGE, sending, sentTurns, type ChatReply, type ChatTurn, type Talking } from "../lib/chat";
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
      <form className="survey-own" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <label className="survey-own">
          <span>{placeholder} Never put a password or key here.</span>
          <GrowText value={text} onText={(v) => change((t) => ({ ...t, text: v }))} />
        </label>
        {text.length > MAX_MESSAGE && <span role="alert">⚠ At most {MAX_MESSAGE} characters.</span>}
        <div className="survey-acts"><Button type="submit" variant="primary" disabled={busy || !text.trim() || text.length > MAX_MESSAGE}>{busy ? "Waiting for Claude Code…" : "Send"}</Button></div>
      </form>
      {error && <p role="alert">⚠ {error}</p>}
      {children}
    </>
  );
}

/** A box in the page, or the panel docked beside it. */
function Frame({ title, dock, children }: { title: string; dock?: boolean; children: ReactNode }) {
  const inside = (
    <>
      <div className="ph"><h2>{title}</h2></div>
      <div className="chatbody">{children}</div>
    </>
  );
  return dock ? <aside className="chatdock" aria-label={title}>{inside}</aside> : <section className="panel chatpanel" aria-label={title}>{inside}</section>;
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
      Each message runs Claude Code once, on your account, with no tools and no spending limit. It gets the project&apos;s name, progress, item titles, what is on hold, what is missing and this conversation: no code, no file contents, no costs. The conversation is not saved.
    </p>
  );
  return (
    <Frame title="Ask about this project" dock>
      {on && <p className="small">Included: <b>{p.name}</b>.</p>}
      {on ? (
        <Box talk={talk} about={[p.path]} ask={(t) => api.sendChat(p, t)} placeholder="What do you want to know?" onItems={onItems} onAnswers={onAnswers}>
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
        {about.length > MAX_HOME_PROJECTS && ` ${about.length - MAX_HOME_PROJECTS} more are left out; choose a project or group under Show.`}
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

/** Ask about several projects, at the top of Home: only those the owner turned on, here or on their own page. */
export function HomeChat({ projects, hidden, talk, dock, onOff }: { projects: Project[]; /** Hide private. */ hidden?: boolean; talk: Talk; /** Beside the page instead of at its top. */ dock?: boolean; onOff?: (path: string) => void }) {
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
    <Frame title="Ask about your projects" dock={dock}>
      {on === null ? <p className="muted small">Reading…</p> : <ChatPick projects={projects} on={on} onChange={allow} />}
      {about.length > 0 && (
        <Box talk={talk} about={paths} ask={(t) => api.sendHomeChat(about, t)} placeholder="Which project needs you, and why?">
          <p className="muted small">
            Each message runs Claude Code once, on your account, with no tools and no spending limit. It gets each project&apos;s name, progress, item titles, what is on hold and what is missing: no code, file contents or costs.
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
