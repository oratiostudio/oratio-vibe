import { useEffect, useRef, useState } from "react";
import { Select } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { isPrivate, isRemote } from "../lib/org";
import { agoText } from "../lib/cache";
import { PERIODS } from "../lib/briefing";
import { chosenOf, holdsPrivate, LEAD_MODELS, LEAD_OFF, LEAD_RUNS, leadAsk, leadText, leftText, modelName, NO_STATUS, noSend, visibilityWord, type Lead, type LeadChange, type LeadModel, type LeadPreview, type LeadStatus } from "../lib/programLead";
import { useNow } from "../lib/useNow";
import type { Start } from "../lib/homeLead";
import type { Project } from "../lib/types";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { Modal } from "./Modal";

interface Props {
  /** The projects Home shows. */ projects: Project[]; /** Every checked-out project. */ all: Project[];
  notes: Record<string, Note>; work: Work | null; useGh: boolean; hidePrivate: boolean; scanning: boolean; within?: string;
  days: number; landed: Record<string, number | null | undefined>;
  /** Worked out without AI. */ facts: string[]; start: Start[]; onOpen: (path: string, itemId?: string) => void;
}

const why = (e: unknown) => String((e as Error)?.message ?? e);

/** The program lead: its settings, the exact text it gets, and its note. A note is written only on a click under that text. */
export function ProgramLead({ projects, all, notes, work, useGh, hidePrivate, scanning, within, days, landed, facts, start, onOpen }: Props) {
  const [lead, setLead] = useState<Lead | null>(null);
  const [status, setStatus] = useState<LeadStatus>(NO_STATUS);
  /** The runs left were read. */
  const [known, setKnown] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [open, setOpen] = useState<"settings" | "preview" | null>(null);
  const [preview, setPreview] = useState<LeadPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const now = useNow();
  /** Goes up when a preview is asked for or closed, so that a late answer is dropped. */
  const asking = useRef(0);
  const sending = useRef(false);
  const look = () => api.programLeadStatus().then((s) => { setKnown(true); if (!sending.current) setStatus(s); }, () => { /* what was known stays */ });
  useEffect(() => { api.programLead().then(setLead, (e) => { setLead(LEAD_OFF); setError(why(e)); }); void look(); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  // a note that was begun before Home was left
  useEffect(() => {
    if (!status.running || sending.current) return;
    const t = setInterval(() => void look(), 3000);
    return () => clearInterval(t);
  }, [status.running]); // eslint-disable-line react-hooks/exhaustive-deps
  const chosen = lead ? chosenOf(projects, lead) : [];
  const change = (c: LeadChange) => {
    if (busy) return;
    setBusy(true); setError(null);
    api.setProgramLead(c).then(setLead, (e) => setError(why(e))).finally(() => setBusy(false));
  };
  const close = () => { asking.current++; setOpen(null); setPreview(null); setError(null); };
  const show = () => {
    if (!lead) return;
    const mine = ++asking.current;
    setPreview(null); setError(null); setFailed(null); setOpen("preview");
    void look();
    api.programLeadPreview(leadAsk(chosen, notes, work, useGh, isDesktop, landed, days, Date.now(), lead.projects.length - chosen.length)).then(
      (p) => { if (mine === asking.current) setPreview(p); },
      (e) => { if (mine === asking.current) setError(why(e)); },
    );
  };
  const hidden = hidePrivate && (chosen.some(isPrivate) || holdsPrivate(preview, all));
  const stop = noSend(status, error ? null : preview, hidden, isDesktop);
  const send = () => {
    if (stop || !preview || sending.current) return;
    sending.current = true;
    setStatus({ ...status, running: true }); setFailed(null); close();
    api.programLeadWrite(preview.id).then(setStatus, (e) => { setFailed(why(e)); setStatus({ ...status, running: false }); })
      .finally(() => { sending.current = false; void look(); });
  };
  return (
    <>
      <LeadPanel facts={facts} start={start} onOpen={onOpen} lead={lead} known={known} status={status} here={chosen.length} within={within} error={open ? null : failed ?? (lead?.on && !status.running ? status.failed : null) ?? error} hidePrivate={hidePrivate} noteHidden={hidePrivate && holdsPrivate(status.note, all)} now={now}
        onSettings={() => { setError(null); setOpen("settings"); }} onWrite={show} />
      {lead && open === "settings" && (
        <Modal label="Program lead settings" contentKey="settings" onClose={close} lead={<b>Program lead settings</b>}>
          <LeadSettings lead={lead} all={all} scanning={scanning} busy={busy} error={error} hidePrivate={hidePrivate} onChange={change} />
        </Modal>
      )}
      {lead && open === "preview" && (
        <Modal label="What will be sent" contentKey={preview ? "text" : "wait"} onClose={close} lead={<b>What will be sent</b>}
          footer={<div className="lead-foot"><span className="muted small" role="status">{stop || `Goes to Anthropic, to ${modelName(lead.model)}. ${leftText(status)}`}</span><button type="button" className="act" aria-disabled={!!stop} onClick={send}>Send and write note</button></div>}>
          <LeadText preview={preview} error={error} hidden={hidden} />
        </Modal>
      )}
    </>
  );
}

const ABOUT = 'An AI can write a short note from "What moved" and "What is stuck", only when you ask. You see the text before it is sent.';

/** Facts and what to start with, both without AI, and the AI's note when one was asked for. */
export function LeadPanel({ facts, start, onOpen, lead, status, known, here, within, error, hidePrivate, noteHidden, now, onSettings, onWrite }: {
  facts: string[]; start: Start[]; onOpen: Props["onOpen"];
  /** Null until its settings are read. */ lead: Lead | null; status: LeadStatus; /** `status` was read. */ known: boolean;
  /** Chosen projects that Home shows. */ here: number; within?: string; error: string | null; hidePrivate: boolean;
  /** The note is about a private project, and those are hidden. */ noteHidden: boolean; now: number; onSettings: () => void; onWrite: () => void;
}) {
  const note = lead?.on ? status.note : null;
  const lists = start.length > 0 || facts.length > 0;
  // only what a click changed is announced, not the settings that arrive after the page
  const news = status.running && lead ? "Writing a note… This can take a few minutes." : note && !noteHidden ? "The last note is above." : "";
  const set = !lead || status.running ? "" : `${leadText(lead, here, within)}${lead.on && known ? ` ${leftText(status)}` : ""}`;
  return (
    <section className="panel" aria-label="Program lead">
      <div className="ph">
        <h2>Program lead</h2>
        {lead && (
          <span className="lead-acts">
            {here > 0 && <button type="button" className="act" onClick={onWrite}>Write note…</button>}
            <button type="button" className="act" onClick={onSettings}>{lead.on ? "Settings" : "Set up"}</button>
          </span>
        )}
      </div>
      {note && (noteHidden ? <p className="pnote">The note is about a private project. Turn off "Hide private" to see it.</p> : <p className="pnote lead-note">{note.text}</p>)}
      {note && <p className="pnote small">Written by {modelName(note.model)}, {agoText(note.at * 1000, Math.max(now, note.at * 1000)).replace(/^updated /, "")}, about {note.projects.length} {note.projects.length === 1 ? "project" : "projects"} and the {PERIODS.find((p) => p.days === note.days)?.label.toLowerCase() ?? `last ${note.days} days`}. An AI can be wrong: check before you act on it. It is gone when the app quits.</p>}
      {lists && (
        <div className="lead-cols">
          {start.length > 0 && (
            <div>
              <h3>Start with</h3>
              <ul className="lead-start">
                {start.map((s, i) => (
                  <li key={i}>
                    <div className="hbody"><span className="htitle">{s.text}</span><span className="hsub">{s.why}{s.project && `, in ${s.project}`}</span></div>
                    {s.path && !isRemote(s) && <button type="button" className="act" aria-label={`Open: ${s.text} (${s.project})`} onClick={() => onOpen(s.path, s.id?.startsWith("i") ? s.id : undefined)}>Open</button>}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {facts.length > 0 && <div><h3>Worth knowing</h3><ul className="lead-facts">{facts.map((f) => <li key={f}>{f}</li>)}</ul></div>}
        </div>
      )}
      <p className="pnote small"><span role="status">{news}</span> {set}{lead && !note && ` ${lists ? "The lists above are made without AI. " : ""}${ABOUT}`}</p>
      {error && <p className="pnote small" role="alert">⚠ {hidePrivate ? "That did not work. Turn off \"Hide private\" to see why." : error}</p>}
    </section>
  );
}

export function LeadSettings({ lead, all, scanning, busy, error, hidePrivate, onChange }: { lead: Lead; all: Project[]; scanning: boolean; busy: boolean; error: string | null; hidePrivate: boolean; onChange: (c: LeadChange) => void }) {
  const known = new Set(all.map((p) => p.path));
  const gone = lead.projects.filter((path) => !known.has(path));
  const list = [...all].sort((a, b) => a.name.localeCompare(b.name));
  const tick = (path: string, on: boolean) => onChange({ set: "project", to: { path, on } });
  return (
    <div className="lead-set">
      <p>
        <b>Each time you ask for a note, facts go to Anthropic</b> through your own Claude Code sign-in, and count toward your Claude usage. It never runs by itself.
        It gets the names of the projects you choose, titles of changes and pull requests, counts, checks and what is stuck. It gets no code, files, costs or prompts.
        At most {LEAD_RUNS} notes in 24 hours, each stopped at about $0.25 by Claude Code's own estimate.
      </p>
      <label><input type="checkbox" checked={lead.on} aria-disabled={busy} onChange={(e) => onChange({ set: "on", to: e.target.checked })} /> Turn on the program lead</label>
      <label className="sort">Model: <Select value={lead.model} onChange={(e) => onChange({ set: "model", to: e.target.value as LeadModel })}>{LEAD_MODELS.map((m) => <Select.Option key={m.id} value={m.id}>{m.label}</Select.Option>)}</Select></label>
      <fieldset>
        <legend>Projects it may use</legend>
        {!list.length && <p className="muted">{scanning ? "Reading projects…" : "No project was found."}</p>}
        <ul className="lead-list">
          {list.map((p) => (
            <li key={p.path}><label><input type="checkbox" checked={lead.projects.includes(p.path)} aria-disabled={busy} onChange={(e) => tick(p.path, e.target.checked)} /> <span>{p.name} <span className="muted small">{visibilityWord(p)}</span></span></label></li>
          ))}
        </ul>
        <p className="muted small">For a private project, its titles are part of the text too.</p>
      </fieldset>
      {gone.length > 0 && (
        <fieldset>
          <legend>Turned on, but not among the projects read now</legend>
          <ul className="lead-list">{gone.map((path) => <li key={path}><label><input type="checkbox" checked aria-disabled={busy} onChange={() => tick(path, false)} /> <span>{hidePrivate ? "A project (its folder is hidden)" : path}</span></label></li>)}</ul>
        </fieldset>
      )}
      {error && <p role="alert">⚠ {hidePrivate ? "The change could not be saved." : `The change could not be saved: ${error}`}</p>}
    </div>
  );
}

export function LeadText({ preview, error, hidden }: { preview: LeadPreview | null; error: string | null; hidden: boolean }) {
  if (hidden) return <p>The text has facts of a private project. Turn off "Hide private" to see it.</p>;
  if (error) return <p role="alert">⚠ The text could not be made: {error}</p>;
  if (!preview) return <p role="status">Making the text…</p>;
  return (
    <>
      <p>This is everything the app sends about your projects, for {preview.projects.length} {preview.projects.length === 1 ? "project" : "projects"}. Nothing is sent until you click "Send and write note".</p>
      <p className="muted small">Claude Code adds details of its own: the date, your system, the path of an empty folder it runs in, and your account's email address. The app also gives it one fixed instruction: "You write one short note from the text you are given. You have no tools."</p>
      <pre className="lead-text">{preview.text}</pre>
    </>
  );
}
