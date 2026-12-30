import { Button } from "@primer/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { homeChatProjects, MAX_MESSAGE, sentTurns, type ChatReply, type ChatTurn } from "../lib/chat";
import type { WaitingAnswer } from "../lib/survey";
import type { Project } from "../lib/types";
import { GrowText } from "./ui";

const message = (e: unknown) => String((e as Error)?.message ?? e);

/** The conversation and the box to type in. */
function Talk({ turns, onTurns, ask, placeholder, onItems, onAnswers, children }: {
  turns: ChatTurn[]; onTurns: (t: ChatTurn[]) => void; ask: (turns: ReturnType<typeof sentTurns>) => Promise<ChatReply>; placeholder: string;
  onItems?: (items: string[]) => void; onAnswers?: (a: WaitingAnswer[]) => void; children?: ReactNode;
}) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const log = useRef<HTMLDivElement>(null);
  // the newest message is in view
  useEffect(() => { const el = log.current; if (el) el.scrollTop = el.scrollHeight; }, [turns]);
  const send = () => {
    const said = text.trim();
    if (!said || busy || said.length > MAX_MESSAGE) return;
    const all: ChatTurn[] = [...turns, { me: true, text: said }];
    setBusy(true); setError(null); onTurns(all); setText("");
    ask(sentTurns(all)).then(
      (r) => onTurns([...all, { me: false, ...r }]),
      (e) => { onTurns(turns); setText(said); setError(message(e)); },
    ).finally(() => setBusy(false));
  };
  return (
    <>
      {turns.length > 0 && <div ref={log} className="chatlog" tabIndex={0}><ChatLog turns={turns} onItems={onItems} onAnswers={onAnswers} /></div>}
      <form className="survey-own" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <label className="survey-own">
          <span>{placeholder} Never put a password or key here.</span>
          <GrowText value={text} onText={setText} />
        </label>
        {text.length > MAX_MESSAGE && <span role="alert">⚠ At most {MAX_MESSAGE} characters.</span>}
        <div className="survey-acts"><Button type="submit" variant="primary" disabled={busy || !text.trim() || text.length > MAX_MESSAGE}>{busy ? "Waiting for Claude Code…" : "Send"}</Button></div>
      </form>
      {error && <p role="alert">⚠ {error}</p>}
      {children}
    </>
  );
}

const Frame = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="panel chatpanel" aria-label={title}>
    <div className="ph"><h2>{title}</h2></div>
    <div className="chatbody">{children}</div>
  </section>
);

/** Ask about one project, on its page. Off until turned on here. A proposal only opens the preview that would save it. */
export function ProjectChat({ p, turns, onTurns, onItems, onAnswers }: {
  p: Project; turns: ChatTurn[]; onTurns: (t: ChatTurn[]) => void;
  /** Opens "Add items" with these; absent while "Edit items" is off. */ onItems?: (items: string[]) => void;
  /** Opens the questions filled in with these. */ onAnswers: (a: WaitingAnswer[]) => void;
}) {
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [facts, setFacts] = useState<string | null>(null);
  const fail = (e: unknown) => setError(message(e));
  useEffect(() => { api.chatOn(p.path).then(setOn, fail); }, [p.path]);
  const allow = (v: boolean) => { setError(null); api.allowChat(p.path, v).then(() => setOn(v), fail); };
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
    <Frame title="Ask about this project">
      {on ? (
        <Talk turns={turns} onTurns={onTurns} ask={(t) => api.sendChat(p, t)} placeholder="What do you want to know?" onItems={onItems} onAnswers={onAnswers}>
          {toggle}
          {note}
          <div><button type="button" className="linkbtn small" onClick={() => { if (facts === null) api.chatFacts(p).then(setFacts, fail); else setFacts(null); }}>{facts === null ? "Show what is sent about the project" : "Hide what is sent"}</button></div>
          {facts !== null && <pre className="starterbox" tabIndex={0}>{facts}</pre>}
        </Talk>
      ) : <>{toggle}{note}</>}
      {error && <p role="alert">⚠ {error}</p>}
    </Frame>
  );
}

/** Ask about several projects, at the top of Home: only those turned on on their own page. */
export function HomeChat({ projects, turns, onTurns }: { projects: Project[]; turns: ChatTurn[]; onTurns: (t: ChatTurn[]) => void }) {
  const [on, setOn] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => { api.chatList().then(setOn, (e) => setError(message(e))); }, []);
  const about = homeChatProjects(projects, on ?? []);
  return (
    <Frame title="Ask about your projects">
      {about.length > 0 ? (
        <Talk turns={turns} onTurns={onTurns} ask={(t) => api.sendHomeChat(about, t)} placeholder="Which project needs you, and why?">
          <p className="muted small">
            Answers from {about.length} project{about.length === 1 ? "" : "s"} with chat on: {about.map((p) => p.name).join(", ")}. Turn others on from their own page. Each message runs Claude Code once, on your account, with no tools and no spending limit, and sends no code, file contents or costs.
          </p>
        </Talk>
      ) : <p className="muted small">{on === null ? "Reading…" : "Open a project and turn on its chat. You can then ask about it here, together with the others you turn on."}</p>}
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
