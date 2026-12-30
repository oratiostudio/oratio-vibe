import { Button } from "@primer/react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { MAX_MESSAGE, sentTurns, type ChatTurn } from "../lib/chat";
import type { WaitingAnswer } from "../lib/survey";
import type { Project } from "../lib/types";
import { Modal } from "./Modal";
import { GrowText } from "./ui";

/** Ask about one project. Off until turned on here. A proposal only opens the preview that would save it. */
export function ChatDialog({ open, p, turns, onTurns, onItems, onAnswers, onClose }: {
  /** Closed, it stays, so that a message on its way and a failed one are not lost. */ open: boolean; p: Project; turns: ChatTurn[]; onTurns: (t: ChatTurn[]) => void;
  /** Opens "Add items" with these; absent while "Edit items" is off. */ onItems?: (items: string[]) => void;
  /** Opens the questions filled in with these. */ onAnswers: (a: WaitingAnswer[]) => void; onClose: () => void;
}) {
  const [on, setOn] = useState<boolean | null>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [facts, setFacts] = useState<string | null>(null);
  const fail = (e: unknown) => setError(String((e as Error)?.message ?? e));
  useEffect(() => { api.chatOn(p.path).then(setOn, fail); }, [p.path]);
  const allow = (v: boolean) => { setError(null); api.allowChat(p.path, v).then(() => setOn(v), fail); };
  const send = () => {
    const said = text.trim();
    if (!said || busy || said.length > MAX_MESSAGE) return;
    const all: ChatTurn[] = [...turns, { me: true, text: said }];
    setBusy(true); setError(null); onTurns(all); setText("");
    api.sendChat(p, sentTurns(all)).then(
      (r) => onTurns([...all, { me: false, ...r }]),
      (e) => { onTurns(turns); setText(said); fail(e); },
    ).finally(() => setBusy(false));
  };
  if (!open) return null;
  return (
    <Modal label={`Ask about ${p.name}`} contentKey="chat" onClose={onClose} lead={<b>Ask about {p.name}</b>}>
      <div className="survey">
        <label>
          <input type="checkbox" checked={!!on} disabled={on === null || busy} onChange={(e) => allow(e.target.checked)} />{" "}
          Let Claude Code answer questions about this project
        </label>
        <p className="muted small">
          Each message you send runs Claude Code once, on your account, with no tools and no spending limit. It gets the project&apos;s name, item titles, what is on hold, what is missing and this conversation: no code, no file contents, no costs. The conversation is not saved.
        </p>
        {on && (
          <>
            <div><button type="button" className="linkbtn small" onClick={() => { if (facts === null) api.chatFacts(p).then(setFacts, fail); else setFacts(null); }}>{facts === null ? "Show what is sent about the project" : "Hide what is sent"}</button></div>
            {facts !== null && <pre className="starterbox" tabIndex={0}>{facts}</pre>}
            <ChatLog turns={turns} onItems={onItems} onAnswers={onAnswers} />
            <form className="survey-own" onSubmit={(e) => { e.preventDefault(); send(); }}>
              <label className="survey-own">
                <span>Your message. Never put a password or key here.</span>
                <GrowText value={text} onText={setText} />
              </label>
              {text.length > MAX_MESSAGE && <span role="alert">⚠ At most {MAX_MESSAGE} characters.</span>}
              <div className="survey-acts"><Button type="submit" variant="primary" disabled={busy || !text.trim() || text.length > MAX_MESSAGE}>{busy ? "Waiting for Claude Code…" : "Send"}</Button></div>
            </form>
          </>
        )}
        {error && <p role="alert">⚠ {error}</p>}
      </div>
    </Modal>
  );
}

export function ChatLog({ turns, onItems, onAnswers }: { turns: ChatTurn[]; onItems?: (items: string[]) => void; onAnswers: (a: WaitingAnswer[]) => void }) {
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
                <Button onClick={() => onAnswers(t.answers!)}>Look at them in the questions</Button>
              </>
            )}
          </div>
        </li>
      ))}
    </ul>
  );
}
