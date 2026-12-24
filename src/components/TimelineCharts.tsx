import { useEffect, useId, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import type { TimelineItem, TimelineMerge, TimelinePoint } from "../lib/types";
import { leadTime } from "../lib/agents";
import type { Bin } from "../lib/briefing";
import { agentCounts, day, DAY_SECS, durationUnit, MAX_WEEKS, median, perWeek, plural, pointLabel, shortDay, statusLabel, ticks, total, weekStart } from "../lib/timeline";

/** Plain SVG charts drawn at their real width, so text stays one size. Values are read by pointer or arrow keys. */

const HEIGHT = 200;
const PAD = { left: 44, right: 10, top: 10, bottom: 22 };

function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(560);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([e]) => e.contentRect.width > 0 && setWidth(Math.round(e.contentRect.width)));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return { ref, width };
}

export function Card({ title, note, wide, full, children }: { title: string; note?: string; wide?: boolean; full?: boolean; children: ReactNode }) {
  return (
    <section className={`tl-card${wide ? " wide" : ""}${full ? " full" : ""}`} aria-label={title}>
      <h3>{title}</h3>
      {note && <p className="tl-note">{note}</p>}
      {children}
    </section>
  );
}

export const Empty = ({ children }: { children: ReactNode }) => <p className="tl-empty">{children}</p>;

export interface Mark { x: number; y?: number; text: string }

interface Frame { width: number; x: (v: number) => number; y: (v: number) => number; active: number | null }

/** Axes, the value line under the chart, and one tab stop that walks the marks. */
function Plot({ name, marks, domain, yTicks, yText, xTicks, children }: {
  name: string; marks: (x: Frame["x"], y: Frame["y"]) => Mark[]; domain: [number, number]; yTicks: number[];
  yText: (v: number) => string; xTicks: (width: number) => { at: number; text: string }[]; children: (f: Frame) => ReactNode;
}) {
  const { ref, width } = useWidth();
  const [active, setActive] = useState<number | null>(null);
  const [from, to] = domain;
  const top = yTicks[yTicks.length - 1] || 1;
  const x = (v: number) => (to > from ? PAD.left + ((v - from) / (to - from)) * (width - PAD.left - PAD.right) : (PAD.left + width - PAD.right) / 2);
  const y = (v: number) => PAD.top + (1 - v / top) * (HEIGHT - PAD.top - PAD.bottom);
  const list = marks(x, y);
  const at = active !== null && active < list.length ? active : null;
  const move = (e: PointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const px = e.clientX - box.left, py = e.clientY - box.top;
    const far = (m: Mark) => Math.hypot(m.x - px, m.y === undefined ? 0 : m.y - py);
    setActive(list.reduce((best, m, i) => (far(m) < far(list[best]) ? i : best), 0));
  };
  const key = (e: KeyboardEvent) => {
    const now = at ?? list.length - 1;
    const next = ({ ArrowLeft: now - 1, ArrowRight: now + 1, Home: 0, End: list.length - 1 } as Record<string, number>)[e.key];
    if (next === undefined) return;
    e.preventDefault();
    setActive(Math.max(0, Math.min(list.length - 1, next)));
  };
  const shown = list[at ?? list.length - 1];
  return (
    <div ref={ref}>
      <div className="tl-plot" tabIndex={0} role="group" aria-label={`${name}. ${plural(list.length, "value")}; use the arrow keys to read them.`} onKeyDown={key} onFocus={() => setActive((i) => i ?? list.length - 1)} onBlur={() => setActive(null)}>
        <svg width={width} height={HEIGHT} viewBox={`0 0 ${width} ${HEIGHT}`} aria-hidden="true" onPointerMove={move} onPointerLeave={() => setActive(null)}>
          {yTicks.map((v) => (
            <g key={v}>
              <line className={v ? "grid" : "base"} x1={PAD.left} x2={width - PAD.right} y1={y(v)} y2={y(v)} />
              <text x={PAD.left - 6} y={y(v) + 4} textAnchor="end">{yText(v)}</text>
            </g>
          ))}
          {xTicks(width).map((t, i, all) => (
            <text key={i} x={x(t.at)} y={HEIGHT - 6} textAnchor={i === all.length - 1 && i > 0 ? "end" : i === 0 && all.length > 1 ? "start" : all.length === 1 ? "end" : "middle"}>{t.text}</text>
          ))}
          {children({ width, x, y, active: at })}
          {at !== null && <line className="cross" x1={list[at].x} x2={list[at].x} y1={PAD.top} y2={HEIGHT - PAD.bottom} />}
        </svg>
      </div>
      <p className="tl-read" aria-live="polite">{shown?.text}</p>
      {/* every value as text: a screen reader that keeps the arrow keys for itself still reaches them */}
      <ul className="tl-sr" aria-label={`${name}: all values`}>{list.map((m, i) => <li key={i}>{m.text}</li>)}</ul>
    </div>
  );
}

/** Start, middle when there is room, and end of a time axis. */
const timeTicks = (from: number, to: number) => (width: number) => {
  if (to - from < DAY_SECS) return [{ at: to, text: shortDay(to) }];
  const mid = width > 420 && to - from >= 4 * DAY_SECS ? [(from + to) / 2] : [];
  return [from, ...mid, to].map((at) => ({ at, text: shortDay(at) }));
};

/** The day the history runs to, and the plot's end a little past it, so today's figures have some width to show in. */
function span(points: TimelinePoint[], now: number) {
  const from = points[0].ts, today = Math.max(now, points[points.length - 1].ts);
  return { from, today, to: today + Math.max(DAY_SECS / 2, (today - from) * 0.03) };
}

/** Progress holds until the next change, and the last one holds until today. */
const steps = (xs: number[], ys: number[], end: number) => xs.map((x, i) => `${i ? `H${x}V` : `M${x} `}${ys[i]}`).join("") + `H${end}`;

export function PercentChart({ points, now }: { points: TimelinePoint[]; now: number }) {
  const { from, today, to } = span(points, now);
  return (
    <Plot name="Percent done over time" domain={[from, to]} yTicks={[0, 25, 50, 75, 100]} yText={(v) => `${v}%`} xTicks={timeTicks(from, today)}
      marks={(x) => points.map((p) => ({ x: x(p.ts), text: pointLabel(p) }))}>
      {({ x, y, active }) => (
        <>
          <path className="line" d={steps(points.map((p) => x(p.ts)), points.map((p) => y(p.percent)), x(to))} />
          {points.map((p, i) => (points.length <= 60 || i === active) && <circle key={p.sha} className="dot-mark" cx={x(p.ts)} cy={y(p.percent)} r={i === active ? 6 : 4} />)}
        </>
      )}
    </Plot>
  );
}

const STATUSES = [["done", "Done"], ["partial", "Partly done"], ["todo", "To do"], ["blocked", "Blocked"]] as const;

/** Stacked step areas. Partly done is striped and blocked is dotted, so colour is not the only cue. */
export function StatusChart({ points, now }: { points: TimelinePoint[]; now: number }) {
  const id = useId().replace(/[^\w-]/g, "");
  const { from, today, to } = span(points, now);
  const fill = (k: string) => (k === "partial" ? `url(#${id}-lines)` : k === "blocked" ? `url(#${id}-dots)` : null);
  const defs = (
    <defs>
      <pattern id={`${id}-lines`} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect className="hatch" width="2" height="6" /></pattern>
      <pattern id={`${id}-dots`} width="6" height="6" patternUnits="userSpaceOnUse"><circle className="hatch" cx="3" cy="3" r="1.5" /></pattern>
    </defs>
  );
  return (
    <>
      <ul className="tl-legend">
        {STATUSES.map(([k, word]) => (
          <li key={k}>
            <svg width="12" height="12" aria-hidden="true">{defs}<rect className={`s-${k}`} width="12" height="12" />{fill(k) && <rect fill={fill(k)!} width="12" height="12" />}</svg>
            {word}
          </li>
        ))}
      </ul>
      <Plot name="Items by status over time" domain={[from, to]} yTicks={ticks(Math.max(...points.map((p) => total(p.counts))))} yText={String} xTicks={timeTicks(from, today)}
        marks={(x) => points.map((p) => ({ x: x(p.ts), text: statusLabel(p) }))}>
        {({ x, y }) => {
          const xs = points.map((p) => x(p.ts));
          let under = points.map(() => 0);
          return (
            <>
              {defs}
              {STATUSES.map(([k]) => {
                const base = under;
                under = under.map((v, i) => v + points[i].counts[k]);
                // along the top to today, then back along the bottom
                let d = steps(xs, under.map(y), x(to)) + `V${y(base[base.length - 1])}`;
                for (let i = points.length - 1; i > 0; i--) d += `H${xs[i]}V${y(base[i - 1])}`;
                d += `H${xs[0]}Z`;
                return <g key={k}><path className={`area s-${k}`} d={d} />{fill(k) && <path d={d} fill={fill(k)!} />}</g>;
              })}
            </>
          );
        }}
      </Plot>
    </>
  );
}

/** Columns per week. `since` marks a first week that was only partly read. */
export function WeekBars({ name, one, many, times, from, now, since }: { name: string; one: string; many: string; times: number[]; from: number; now: number; since?: number | null }) {
  const weeks = perWeek(times, from, now);
  const first = weeks[0].start, end = weekStart(now) + 7 * DAY_SECS;
  const label = (w: { start: number; count: number }) =>
    `Week of ${day(w.start)}: ${plural(w.count, one, many)}${w.start === weekStart(now) ? " so far" : ""}${since && w.start === weekStart(since) ? ` (read from ${day(since)})` : ""}`;
  const mid = (start: number) => start + 3.5 * DAY_SECS;
  return (
    <>
    {weekStart(from) < first && <p className="tl-note">The last {MAX_WEEKS} weeks.</p>}
      <Plot name={name} domain={[first, end]} yTicks={ticks(Math.max(...weeks.map((w) => w.count)))} yText={String}
        xTicks={() => (weeks.length > 1 ? [{ at: first, text: shortDay(first) }, { at: end, text: "this week" }] : [{ at: end, text: "this week" }])}
        marks={(x) => weeks.map((w) => ({ x: x(mid(w.start)), text: label(w) }))}>
        {({ x, y, active }) => weeks.map((w, i) => {
          if (!w.count) return null;
          const wide = Math.max(3, Math.min(24, x(first + 7 * DAY_SECS) - x(first) - 2));
          const left = x(mid(w.start)) - wide / 2, top = y(w.count), r = Math.min(4, wide / 2, y(0) - top);
          return <path key={w.start} className={`column${i === active ? " on" : ""}`} d={`M${left} ${y(0)}V${top + r}q0 ${-r} ${r} ${-r}h${wide - 2 * r}q${r} 0 ${r} ${r}V${y(0)}Z`} />;
        })}
      </Plot>
    </>
  );
}

/** One dot per merged pull request, with the median as a named dashed line. */
export function MergeTimes({ merged, from, now }: { merged: TimelineMerge[]; from: number; now: number }) {
  const timed = merged.filter((m) => m.leadTimeSecs !== null);
  const secs = timed.map((m) => m.leadTimeSecs!);
  const unit = durationUnit(Math.max(...secs));
  const marks = ticks(Math.max(...secs) / unit.secs);
  const middle = median(secs)!;
  const start = Math.min(from, timed[0].mergedAt), to = Math.max(now, timed[timed.length - 1].mergedAt);
  return (
    <Plot name={`Time to merge of ${plural(timed.length, "pull request")}, median ${leadTime(middle)}`} domain={[start, to]} yTicks={marks} yText={(v) => `${v} ${unit.word}`} xTicks={timeTicks(start, to)}
      marks={(x, y) => timed.map((m) => ({ x: x(m.mergedAt), y: y(m.leadTimeSecs! / unit.secs), text: `#${m.number}, merged ${day(m.mergedAt)}: ${leadTime(m.leadTimeSecs)} to merge` }))}>
      {({ width, x, y, active }) => (
        <>
          <line className="ref" x1={PAD.left} x2={width - PAD.right} y1={y(middle / unit.secs)} y2={y(middle / unit.secs)} />
          <text x={PAD.left + 4} y={y(middle / unit.secs) - 4}>median {leadTime(middle)}</text>
          {timed.map((m, i) => <circle key={m.number} className="dot-mark" cx={x(m.mergedAt)} cy={y(m.leadTimeSecs! / unit.secs)} r={i === active ? 6 : 4} />)}
        </>
      )}
    </Plot>
  );
}

/** Finished items per authoring agent, as labelled bars. */
export function AgentBars({ done }: { done: TimelineItem[] }) {
  const rows = agentCounts(done);
  const most = Math.max(...rows.map((r) => r.count));
  return (
    <ul className="tl-bars">
      {rows.map((r) => (
        <li key={r.name}>
          <span>{r.name}</span>
          <span className="track" aria-hidden="true"><i style={{ width: `${(r.count / most) * 100}%` }} /></span>
          <span>{plural(r.count, "item")}, {Math.round((r.count / done.length) * 100)}%</span>
        </li>
      ))}
    </ul>
  );
}

/** Changes that landed, one column for each hour or day of the period. */
export function LandedBars({ bins, name }: { bins: Bin[]; name: string }) {
  const hourly = bins.length > 1 && bins[1].from - bins[0].from <= 3_600_000;
  const end = bins.length - 1;
  const label = (b: Bin, i: number) => `${b.label}: ${plural(b.count, "change")}${i === end ? " so far" : i === 0 && !hourly ? " (part of the day)" : ""}`;
  return (
    <Plot name={name} domain={[0, bins.length]} yTicks={ticks(Math.max(...bins.map((b) => b.count)))} yText={String}
      xTicks={() => [{ at: 0, text: bins[0].label }, { at: bins.length, text: hourly ? "now" : "today" }]}
      marks={(x) => bins.map((b, i) => ({ x: x(i + 0.5), text: label(b, i) }))}>
      {({ x, y, active }) => bins.map((b, i) => {
        if (!b.count) return null;
        const wide = Math.max(3, Math.min(32, x(1) - x(0) - 2));
        const left = x(i + 0.5) - wide / 2, top = y(b.count), r = Math.min(4, wide / 2, y(0) - top);
        return <path key={b.from} className={`column${i === active ? " on" : ""}`} d={`M${left} ${y(0)}V${top + r}q0 ${-r} ${r} ${-r}h${wide - 2 * r}q${r} 0 ${r} ${r}V${y(0)}Z`} />;
      })}
    </Plot>
  );
}
