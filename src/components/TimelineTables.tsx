import type { Timeline } from "../lib/types";
import { AGENT_NAMES, CONFIDENCE, leadTime } from "../lib/agents";
import { changeText, day, DAY_SECS, itemText, median, noMergesText, percentChange, plural, SOURCE_WORDS, timelineNotes } from "../lib/timeline";
import { AgentBars, Card, Empty, MergeTimes, PercentChart, StatusChart, WeekBars } from "./TimelineCharts";

/** A few figures that answer "is it moving?". A figure with no data behind it is left out. */
function Summary({ t, now }: { t: Timeline; now: number }) {
  const last = t.points[t.points.length - 1];
  const finished = t.done.filter((i) => i.doneAt !== null && i.doneAt > now - 7 * DAY_SECS).length;
  const month = now - 30 * DAY_SECS;
  // a cut list is only whole from `mergedSince` on, so the figures and their words start there
  const cut = t.mergedSince !== null && t.mergedSince > month;
  const from = cut ? t.mergedSince! : month;
  const merged = t.merged.filter((m) => m.mergedAt >= from);
  const readMerges = t.merged.length > 0 || t.github === "ok";
  const period = cut ? `since ${day(from)}` : "in the last 30 days";
  const middle = median(merged.flatMap((m) => (m.leadTimeSecs === null ? [] : [m.leadTimeSecs])));
  if (!last && !readMerges) return null;
  return (
    <dl className="tl-figures">
      {last && <div><dt>Done</dt><dd><b>{last.percent}%</b><span>{percentChange(t.points, now)}</span></dd></div>}
      {last && <div><dt>Items finished</dt><dd><b>{finished}</b><span>in the last 7 days</span></dd></div>}
      {last && <div className={last.counts.blocked ? "bad" : undefined}><dt>Blocked</dt><dd><b>{last.counts.blocked}</b><span>{last.counts.blocked ? "⚠ waiting now" : "nothing waiting"}</span></dd></div>}
      {readMerges && <div><dt>Pull requests merged</dt><dd><b>{merged.length}</b><span>{period}</span></dd></div>}
      {middle !== null && <div><dt>Median time to merge</dt><dd><b>{leadTime(middle)}</b><span>{period}</span></dd></div>}
    </dl>
  );
}

function Charts({ t, now }: { t: Timeline; now: number }) {
  const { points, merged } = t;
  const finished = t.done.flatMap((i) => (i.doneAt === null ? [] : [i.doneAt]));
  const undated = t.done.length - finished.length;
  const start = points[0]?.ts ?? merged[0]?.mergedAt ?? now;
  // a cut pull request list is only whole from `mergedSince` on
  const mergeStart = t.mergedSince ?? Math.min(start, merged[0]?.mergedAt ?? now);
  const counted = t.mergedSince === null ? merged : merged.filter((m) => m.mergedAt >= t.mergedSince!);
  const timed = merged.some((m) => m.leadTimeSecs !== null);
  const noMerges = t.mergedSince === null || (t.github !== "ok" && t.github !== "partial") ? noMergesText(t.github)
    : `None of the most recently updated pull requests was merged since ${day(t.mergedSince)}. Older ones are not read.`;
  const noHistory = "There is no task list history to draw. Commit a change to the task list to start it.";
  return (
    <div className="tl-grid">
      <Card title="Percent done" wide>{points.length ? <PercentChart points={points} now={now} /> : <Empty>{noHistory}</Empty>}</Card>
      <Card title="Items by status">{points.length ? <StatusChart points={points} now={now} /> : <Empty>{noHistory}</Empty>}</Card>
      <Card title="Items finished per week" note={finished.length && undated ? `${plural(undated, "finished item")} with no finish date ${undated === 1 ? "is" : "are"} not counted.` : undefined}>
        {finished.length ? <WeekBars name="Items finished per week" one="item finished" many="items finished" times={finished} from={start} now={now} />
          : <Empty>No finished item has a finish date yet. Tick an item in the task list and commit it.</Empty>}
      </Card>
      <Card title="Pull requests merged per week" note={t.mergedSince === null ? undefined : `Only the most recently updated pull requests are read, so this starts on ${day(t.mergedSince)}.`}>
        {counted.length ? <WeekBars name="Pull requests merged per week" one="merge" many="merges" times={counted.map((m) => m.mergedAt)} from={mergeStart} since={t.mergedSince} now={now} />
          : <Empty>{noMerges}</Empty>}
      </Card>
      <Card title="Time to merge" note={`From a pull request's first commit to its merge. The median line covers every dot.${t.mergedSince === null ? "" : " Only the most recently updated pull requests are read, so older merges can be missing."}`}>
        {timed ? <MergeTimes merged={merged} from={mergeStart} now={now} />
          : <Empty>{merged.length ? "The commits of the merged pull requests could not be read. Read again to retry." : noMerges}</Empty>}
      </Card>
      <Card title="Finished items by agent" note="Read from metadata anyone can type, so for reporting only." full>
        {t.done.length ? <AgentBars done={t.done} /> : <Empty>No finished item yet. Agents show up here once items are ticked.</Empty>}
      </Card>
    </div>
  );
}

/** Summary, charts, progress table and finished items. Plain elements only, so it renders in a test. */
export function TimelineTables({ timeline: t, isPrivate, hidePrivate, now = Date.now() / 1000 }: { timeline: Timeline; isPrivate: boolean; hidePrivate: boolean; now?: number }) {
  const masked = isPrivate && hidePrivate;
  return (
    <>
      {timelineNotes(t, masked).map((n) => <p key={n} className="muted small">⚠ {n}</p>)}
      <Summary t={t} now={now} />
      <Charts t={t} now={now} />
      {t.points.length > 0 && (
        <div className="tl-scroll" role="group" aria-label="Progress by day" tabIndex={0}>
          <table className="tl-table">
            <caption>Progress by day</caption>
            <thead><tr><th>Day</th><th>Done</th><th>Partly done</th><th>To do</th><th>Blocked</th><th>Percent</th><th>Change since the row below</th></tr></thead>
            <tbody>
              {t.points.map((p, i) => (
                <tr key={p.sha}>
                  <th scope="row">{day(p.ts)}</th>
                  <td>{p.counts.done}</td><td>{p.counts.partial}</td><td>{p.counts.todo}</td><td>{p.counts.blocked}</td><td>{p.percent}%</td>
                  <td>{changeText(p, t.points[i - 1])}</td>
                </tr>
              )).reverse()}
            </tbody>
          </table>
        </div>
      )}
      {t.done.length > 0 && (
        <div className="tl-wide" role="group" aria-label="Finished items" tabIndex={0}>
          <table className="tl-table">
            <caption>Finished items</caption>
            <thead><tr><th>Finished</th><th>Item</th><th>Agent</th><th>Time to merge</th><th>Time on the list</th><th>Pull requests</th></tr></thead>
            <tbody>
              {t.done.map((i) => (
                <tr key={`${i.file}:${i.line}`}>
                  <td>{i.doneAt === null ? "Not seen" : day(i.doneAt)}</td>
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
        </div>
      )}
    </>
  );
}
