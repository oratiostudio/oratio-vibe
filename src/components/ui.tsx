import { useLayoutEffect, useRef, useState } from "react";
import { Button, Label } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import type { Counts, State } from "../lib/types";
import type { ToCopy } from "../lib/tool";
import { UNLOCK } from "../lib/board";
import { LANES, STATE_META } from "../lib/format";

/** Progress ring: the number is always printed, colour is only reinforcement. */
/** The share done in the middle; with `counts`, the ring is split by state in the same colours as the labels beside it. */
export function Ring({ percent, size = 64, empty = false, counts }: { percent: number; size?: number; empty?: boolean; counts?: Counts }) {
  const stroke = Math.max(6, size / 9);
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const total = counts ? counts.done + counts.partial + counts.todo + counts.blocked : 0;
  // done, then in progress, then blocked; what is left (next) stays the grey track
  const parts = counts && total > 0
    ? ([["done", counts.done, "var(--fgColor-success)"], ["now", counts.partial, "var(--fgColor-accent)"], ["blocked", counts.blocked, "var(--fgColor-danger)"]] as const).filter(([, n]) => n > 0)
    : [["done", percent, "var(--fgColor-success)"] as const];
  const whole = counts && total > 0 ? total : 100;
  let at = 0;
  const label = empty ? "No roadmap items found" : counts && total > 0
    ? `${percent}% done: ${counts.done} done, ${counts.partial} now, ${counts.blocked} blocked, ${counts.todo} next`
    : `${percent}% done`;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label}>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--borderColor-muted)" strokeWidth={stroke} />
      {!empty && parts.map(([k, n, colour]) => {
        const len = (c * n) / whole;
        const gap = parts.length > 1 ? Math.min(2, len / 2) : 0;
        const el = (
          <circle key={k} cx={size / 2} cy={size / 2} r={r} fill="none" stroke={colour} strokeWidth={stroke}
            strokeDasharray={`${Math.max(0, len - gap)} ${c}`} strokeDashoffset={-at} transform={`rotate(-90 ${size / 2} ${size / 2})`} />
        );
        at += len;
        return el;
      })}
      <text x="50%" y="50%" dominantBaseline="central" textAnchor="middle" fontSize={size * (empty ? 0.3 : 0.28)} fontWeight={700} fill="var(--fgColor-default)">
        {empty ? "—" : `${percent}%`}
      </text>
    </svg>
  );
}

const VARIANT = { now: "accent", next: "secondary", blocked: "danger", done: "success" } as const;

/** Primer Label coloured by lane. Always carries a glyph and a word, so state never depends on colour alone. */
export function Tag({ lane, children }: { lane: keyof typeof VARIANT; children: React.ReactNode }) {
  return <Label variant={VARIANT[lane]} size="large">{children}</Label>;
}

/** One stat pill: glyph + count + word. */
export function Pill({ s, n }: { s: State; n: number }) {
  const m = STATE_META[s];
  return <Tag lane={m.lane as keyof typeof VARIANT}><span className="tagbody"><span aria-hidden>{m.glyph}</span><b>{n}</b><span>{m.label}</span></span></Tag>;
}

/** Stacked bar of the four states, in the same order as the lanes. */
export function Bar({ counts }: { counts: Counts }) {
  const t = counts.done + counts.partial + counts.todo + counts.blocked;
  if (!t) return <div className="bar empty" />;
  return (
    <div className="bar" aria-hidden>
      {LANES.map((s) => counts[s] > 0 && <i key={s} className={STATE_META[s].lane} style={{ width: `${(counts[s] / t) * 100}%` }} />)}
    </div>
  );
}

export function AgentBadge({ agentic, signals }: { agentic: boolean; signals: string[] }) {
  return agentic
    ? <Label variant="done" title={signals.join("\n")}>🤖 Uses AI agents</Label>
    : <Label variant="secondary" title="No files for AI agents and no commits written by one were found">No AI agents seen</Label>;
}

/** A text box as high as its text, so that nothing in it is out of view. `oneLine`: a line break becomes a space. */
export function GrowText({ oneLine, onText, ...rest }: { value: string; oneLine?: boolean; onText: (s: string) => void } & Omit<React.TextareaHTMLAttributes<HTMLTextAreaElement>, "value" | "onChange">) {
  const box = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const fit = () => {
      const el = box.current;
      if (!el) return;
      el.style.height = "auto";
      el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
    };
    fit();
    // a box in a dialog that is not shown yet has no height to measure: fit again once it has a width, and when the width changes
    let width = box.current?.clientWidth;
    const seen = new ResizeObserver(() => {
      if (box.current && box.current.clientWidth !== width) { width = box.current.clientWidth; fit(); }
    });
    if (box.current) seen.observe(box.current);
    return () => seen.disconnect();
  }, [rest.value]);
  return <textarea ref={box} rows={oneLine ? 1 : 3} {...rest} onChange={(e) => onText(oneLine ? e.target.value.replace(/\s*\n\s*/g, " ") : e.target.value)} />;
}

/** Offers a text again that could not be copied on its own. */
export function CopyLater({ u, masked }: { u: ToCopy | null; masked: boolean }) {
  const c = useCopy();
  const [refused, setRefused] = useState<ToCopy | null>(null);
  if (!u) return null;
  return (
    <>
      <Button leadingVisual={CopyIcon} onClick={() => c.copy("later", u.text).then(() => setRefused(null), () => setRefused(u))}>{c.done === "later" ? "Copied ✓" : `Copy the ${u.what}`}</Button>
      {refused === u && <p className="muted small" role="alert">Copying was refused. {masked ? `${UNLOCK} to see the ${u.what} here and copy it by hand.` : `Copy the ${u.what} by hand:`}</p>}
      {refused === u && !masked && <pre className="starterbox" tabIndex={0}>{u.text}</pre>}
    </>
  );
}

export function useCopy() {
  const [done, setDone] = useState<string | null>(null);
  return {
    done,
    /** A text that has yet to be read goes to the clipboard as a promise: a webview may refuse to copy when the click is long past. */
    copy: async (key: string, text: string | Promise<string>) => {
      let copied = false;
      if (typeof text !== "string" && typeof ClipboardItem !== "undefined") {
        try {
          await navigator.clipboard.write([new ClipboardItem({ "text/plain": text.then((t) => new Blob([t], { type: "text/plain" })) })]);
          copied = true;
        } catch { /* a webview that takes no promise */ }
      }
      if (!copied) await navigator.clipboard.writeText(await text);
      setDone(key);
      setTimeout(() => setDone((d) => (d === key ? null : d)), 1500);
    },
  };
}
