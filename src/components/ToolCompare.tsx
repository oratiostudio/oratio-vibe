import { useEffect, useState } from "react";
import { Select } from "@primer/react";
import { api } from "../lib/api";
import { ABILITIES, addUp, CAN, COMPARE_PERIODS, compareNotes, share, toolName, type Can, type Compared } from "../lib/compare";
import type { Project } from "../lib/types";

/** The tools side by side, over the projects given. Reads the saved record when it opens and when the period changes. */
export function ToolCompare({ projects, hidePrivate }: { projects: Project[]; hidePrivate: boolean }) {
  const [days, setDays] = useState(COMPARE_PERIODS[0].days);
  const [got, setGot] = useState<{ key: string; list: Compared[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const paths = projects.filter((p) => p.git).map((p) => p.path);
  const key = JSON.stringify([days, paths]);
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      api.compareTools(paths, Math.floor(Date.now() / 1000) - days * 86_400).then(
        (list) => { if (live) { setGot({ key, list }); setError(null); } },
        (e) => { if (live) setError(String(e?.message ?? e)); },
      );
    }, 200);
    return () => { live = false; clearTimeout(t); };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <section className="panel" aria-label="Compare the tools">
      <div className="ph">
        <h2>Compare the tools</h2>
        <label className="sort">Period: <Select value={String(days)} onChange={(e) => setDays(Number(e.target.value))}>{COMPARE_PERIODS.map((p) => <Select.Option key={p.days} value={String(p.days)}>{p.label}</Select.Option>)}</Select></label>
      </div>
      {error ? <p className="pnote" role="alert">⚠ The saved records could not be read{hidePrivate ? "" : `: ${error}`}.</p>
        : got?.key === key ? <CompareTable list={got.list} asked={paths.length} now={Math.floor(Date.now() / 1000)} /> : <p className="pnote" role="status">Reading the saved records…</p>}
      <Abilities />
    </section>
  );
}

export function CompareTable({ list, asked, now }: { list: Compared[]; asked: number; /** In seconds. */ now: number }) {
  const rows = addUp(list);
  return (
    <div className="pnote">
      <p>What became of the changes that landed. This is not a ranking: the projects and the tasks differ.</p>
      {rows.length === 0 ? <p>No saved change in this period.</p> : (
        <table className="agents">
          <thead><tr><th>Tool</th><th>Changes landed</th><th>Through a pull request</th><th>Checks passed before landing</th><th>Broke a check after landing</th><th>Reviewed by another person</th><th>Your spot checks</th></tr></thead>
          <tbody>
            {rows.map((t) => (
              <tr key={t.tool ?? ""}>
                <th scope="row">{toolName(t.tool)}</th>
                <td>{t.changes}</td>
                <td>{share(t.byPull, t.wayKnown)}</td>
                <td>{share(t.passed, t.checked)}{t.noChecks > 0 && `, ${t.noChecks} without checks`}</td>
                <td>{share(t.broke, t.afterKnown)}</td>
                <td>{share(t.reviewed, t.reviewKnown)}</td>
                <td>{t.spotPassed + t.spotFailed ? `${t.spotPassed} passed, ${t.spotFailed} failed` : "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <ul className="muted small">{compareNotes(list, asked, now).map((x) => <li key={x}>{x}</li>)}</ul>
    </div>
  );
}

function Abilities() {
  const cell = (c: Can) => <span className="verdict" data-tone={CAN[c].tone}><span aria-hidden="true">{CAN[c].glyph}</span> {CAN[c].word}</span>;
  return (
    <details className="hmore">
      <summary>What this app can do with each tool</summary>
      <div className="pnote">
        <table className="agents">
          <thead><tr><th>Tool</th><th>Told by its signs</th><th>Started from here</th><th>Sessions seen</th><th>Tokens read</th><th>Allowed in the lead runner</th><th>Note</th></tr></thead>
          <tbody>{ABILITIES.map((a) => <tr key={a.tool}><th scope="row">{a.tool}</th><td>{cell(a.signs)}</td><td>{cell(a.launch)}</td><td>{cell(a.sessions)}</td><td>{cell(a.tokens)}</td><td>{cell(a.runner)}</td><td>{a.note}</td></tr>)}</tbody>
        </table>
      </div>
    </details>
  );
}
