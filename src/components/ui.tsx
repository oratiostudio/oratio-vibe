import { useLayoutEffect, useRef, useState } from "react";
import { Label } from "@primer/react";
import type { Counts, State } from "../lib/types";
import { LANES, STATE_META } from "../lib/format";

/** Progress ring: the number is always printed, colour is only reinforcement. */
export function Ring({ percent, size = 64, empty = false }: { percent: number; size?: number; empty?: boolean }) {
  const stroke = Math.max(6, size / 9);
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={empty ? "No roadmap items found" : `${percent}% done`}>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--borderColor-muted)" strokeWidth={stroke} />
      {!empty && (
        <circle
          cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--fgColor-success)" strokeWidth={stroke} strokeLinecap="round"
          strokeDasharray={`${(c * percent) / 100} ${c}`} transform={`rotate(-90 ${size / 2} ${size / 2})`}
        />
      )}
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
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, [rest.value]);
  return <textarea ref={box} rows={oneLine ? 1 : 3} {...rest} onChange={(e) => onText(oneLine ? e.target.value.replace(/\s*\n\s*/g, " ") : e.target.value)} />;
}

export function useCopy() {
  const [done, setDone] = useState<string | null>(null);
  return {
    done,
    copy: async (key: string, text: string) => {
      await navigator.clipboard.writeText(text);
      setDone(key);
      setTimeout(() => setDone((d) => (d === key ? null : d)), 1500);
    },
  };
}
