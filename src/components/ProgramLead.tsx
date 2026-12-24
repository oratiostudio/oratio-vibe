import { useEffect, useRef, useState } from "react";
import { Select } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { isPrivate } from "../lib/org";
import { chosenOf, holdsPrivate, LEAD_MODELS, LEAD_OFF, leadAsk, leadText, visibilityWord, type Lead, type LeadChange, type LeadModel, type LeadPreview } from "../lib/programLead";
import type { Project } from "../lib/types";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { Modal } from "./Modal";

interface Props {
  /** The projects Home shows. */ projects: Project[]; /** Every checked-out project. */ all: Project[];
  notes: Record<string, Note>; work: Work | null; useGh: boolean; hidePrivate: boolean; scanning: boolean; within?: string;
  days: number; landed: Record<string, number | null | undefined>;
}

const why = (e: unknown) => String((e as Error)?.message ?? e);

/** The program lead's switch, its projects and model, and the exact text it would get. This version sends nothing. */
export function ProgramLead({ projects, all, notes, work, useGh, hidePrivate, scanning, within, days, landed }: Props) {
  const [lead, setLead] = useState<Lead | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<"settings" | "preview" | null>(null);
  const [preview, setPreview] = useState<LeadPreview | null>(null);
  const [busy, setBusy] = useState(false);
  /** Goes up when a preview is asked for or closed, so that a late answer is dropped. */
  const asking = useRef(0);
  useEffect(() => { api.programLead().then(setLead, (e) => { setLead(LEAD_OFF); setError(why(e)); }); }, []);
  if (!lead) return null;
  const chosen = chosenOf(projects, lead);
  const change = (c: LeadChange) => {
    if (busy) return;
    setBusy(true); setError(null);
    api.setProgramLead(c).then(setLead, (e) => setError(why(e))).finally(() => setBusy(false));
  };
  const close = () => { asking.current++; setOpen(null); setPreview(null); setError(null); };
  const show = () => {
    const mine = ++asking.current;
    setPreview(null); setError(null); setOpen("preview");
    api.programLeadPreview(leadAsk(chosen, notes, work, useGh, isDesktop, landed, days, Date.now(), lead.projects.length - chosen.length)).then(
      (p) => { if (mine === asking.current) setPreview(p); },
      (e) => { if (mine === asking.current) setError(why(e)); },
    );
  };
  return (
    <>
      <LeadPanel lead={lead} here={chosen.length} within={within} error={open || hidePrivate ? null : error} onSettings={() => { setError(null); setOpen("settings"); }} onPreview={show} />
      {open === "settings" && (
        <Modal label="Program lead settings" contentKey="settings" onClose={close} lead={<b>Program lead settings</b>}>
          <LeadSettings lead={lead} all={all} scanning={scanning} busy={busy} error={error} hidePrivate={hidePrivate} onChange={change} />
        </Modal>
      )}
      {open === "preview" && (
        <Modal label="What the program lead would get" contentKey={preview ? "text" : "wait"} onClose={close} lead={<b>What the program lead would get</b>}>
          <LeadText preview={preview} error={error} hidden={hidePrivate && (chosen.some(isPrivate) || holdsPrivate(preview, all))} />
        </Modal>
      )}
    </>
  );
}

export function LeadPanel({ lead, here, within, error, onSettings, onPreview }: { lead: Lead; /** Chosen projects that Home shows. */ here: number; within?: string; error: string | null; onSettings: () => void; onPreview: () => void }) {
  return (
    <section className="panel" aria-label="Program lead">
      <div className="ph">
        <h2>Program lead</h2>
        <span className="lead-acts">
          {here > 0 && <button type="button" className="act" onClick={onPreview}>Preview text</button>}
          <button type="button" className="act" onClick={onSettings}>{lead.on ? "Settings" : "Set up"}</button>
        </span>
      </div>
      <p className="pnote" role="status">{leadText(lead, here, within)}</p>
      <p className="pnote small">An AI that will write a short note from "What moved" and "What is stuck". This version only shows the text it would get: nothing is sent.</p>
      {error && <p className="pnote small" role="alert">⚠ {error}</p>}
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
        In a later version the program lead will send facts to Anthropic, through your own Claude Code sign-in, each time you ask it for a note. That will count toward your Claude usage.
        It gets the names of the projects you choose, titles of changes and pull requests, counts, checks and what is stuck. It gets no code, files, costs or prompts. <b>This version sends nothing.</b>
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
      <p>This is everything it would get, for {preview.projects.length} {preview.projects.length === 1 ? "project" : "projects"}. Nothing was sent.</p>
      <pre className="lead-text">{preview.text}</pre>
    </>
  );
}
