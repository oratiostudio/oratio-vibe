import type { Timeline } from "../lib/types";
import { AGENT_NAMES, CONFIDENCE, leadTime } from "../lib/agents";
import { CHART, day, itemText, progressLine, SOURCE_WORDS, timelineNotes } from "../lib/timeline";

/** The progress chart, its table and the finished items. Plain elements only, so it renders in a test. */
export function TimelineTables({ timeline: t, isPrivate, hidePrivate }: { timeline: Timeline; isPrivate: boolean; hidePrivate: boolean }) {
  const masked = isPrivate && hidePrivate;
  const { dots, path } = progressLine(t.points);
  const { width, height, left, right, top, bottom } = CHART;
  const gridY = (percent: number) => top + (1 - percent / 100) * (height - top - bottom);
  return (
    <>
      {timelineNotes(t, masked).map((n) => <p key={n} className="muted small">⚠ {n}</p>)}
      {t.points.length > 0 && (
        <>
          <h3 className="h3">Percent done over time</h3>
          <svg className="timeline-chart" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`Percent done, from ${dots[0].label} to ${dots[dots.length - 1].label}`}>
            {[0, 50, 100].map((v) => (
              <g key={v}>
                <line className="grid" x1={left} x2={width - right} y1={gridY(v)} y2={gridY(v)} />
                <text x={left - 6} y={gridY(v) + 4} textAnchor="end">{v}%</text>
              </g>
            ))}
            <text x={left} y={height - 6}>{day(t.points[0].ts)}</text>
            {t.points.length > 1 && <text x={width - right} y={height - 6} textAnchor="end">{day(t.points[t.points.length - 1].ts)}</text>}
            <path className="line" d={path} />
            {dots.map((d, i) => (
              <g key={i}>
                <title>{d.label}</title>
                <circle cx={d.x} cy={d.y} r={4} />
                <circle className="hit" cx={d.x} cy={d.y} r={10} />
              </g>
            ))}
          </svg>
          <details>
            <summary className="small">Progress as a table</summary>
            <table className="agents">
              <thead><tr><th>Day</th><th>Done</th><th>Partly done</th><th>To do</th><th>Blocked</th><th>Percent</th></tr></thead>
              <tbody>
                {[...t.points].reverse().map((p) => (
                  <tr key={p.sha}>
                    <th scope="row">{day(p.ts)}</th>
                    <td>{p.counts.done}</td><td>{p.counts.partial}</td><td>{p.counts.todo}</td><td>{p.counts.blocked}</td><td>{p.percent}%</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </details>
        </>
      )}
      {t.done.length > 0 && (
        <table className="agents">
          <caption className="h3">Finished items</caption>
          <thead><tr><th>Finished</th><th>Item</th><th>Agent</th><th>Lead time</th><th>Time on the list</th><th>Pull requests</th></tr></thead>
          <tbody>
            {t.done.map((i) => (
              <tr key={`${i.file}:${i.line}`}>
                <td>{i.doneAt === null ? "Before the history read" : day(i.doneAt)}</td>
                <th scope="row">{itemText(i, isPrivate, hidePrivate)}</th>
                <td>
                  {i.agents.length === 0 ? "Unknown" : i.agents.map((a) => {
                    const c = CONFIDENCE[a.confidence];
                    return (
                      <div key={a.agent}>
                        {AGENT_NAMES[a.agent]} {a.role === "authored" ? "authored" : "involved"}, <span className="verdict" data-tone={c.tone}><span aria-hidden="true">{c.glyph}</span> {c.word}</span>
                      </div>
                    );
                  })}
                  {i.source !== "none" && <div className="muted">{SOURCE_WORDS[i.source]}</div>}
                  {i.conflict && <div>⚠ more than one author</div>}
                  {i.commitsUnread && <div className="muted">commits not read</div>}
                </td>
                <td>{leadTime(i.leadTimeSecs)}</td>
                <td>{leadTime(i.openSecs)}</td>
                <td>{i.pulls.map((n) => `#${n}`).join(", ") || "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </>
  );
}
