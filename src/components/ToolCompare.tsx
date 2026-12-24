import { useEffect, useState } from "react";
import { Select } from "@primer/react";
import { useAmounts } from "../lib/amounts";
import { api } from "../lib/api";
import { ABILITIES, addUp, CAN, COMPARE_PERIODS, compareNotes, modelRows, readTokens, share, tokenNotes, tokensBy, toolName, type By, type Can, type Compared, type Tokens } from "../lib/compare";
import { usageLogsOn, USAGE_TOOL } from "../lib/cost";
import type { Project } from "../lib/types";

/** The tools or models side by side, over the projects given. Reads the saved record when it opens and when the period changes. */
export function ToolCompare({ projects, hidePrivate }: { projects: Project[]; hidePrivate: boolean }) {
  const [days, setDays] = useState(COMPARE_PERIODS[0].days);
  const [by, setBy] = useState<By>("tool");
  const [tokens, setTokens] = useState<{ key: string; t: Tokens } | null>(null);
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
  const model = by === "model";
  useEffect(() => {
    if (!model) return;
    let live = true;
    const since = new Date(Date.now() - days * 86_400_000).toISOString();
    const t = setTimeout(() => {
      readTokens(paths, (p) => live && usageLogsOn(localStorage, p), (p) => api.usageFolders(p, USAGE_TOOL), (p) => api.readUsage(p, USAGE_TOOL, since))
        .then((got) => { if (live) setTokens({ key, t: got }); });
    }, 200);
    return () => { live = false; clearTimeout(t); };
  }, [key, model]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <section className="panel" aria-label="Compare the tools">
      <div className="ph">
        <h2>Compare the tools</h2>
        <label className="sort">By: <Select value={by} onChange={(e) => setBy(e.target.value as By)}><Select.Option value="tool">Tool</Select.Option><Select.Option value="model">Model</Select.Option></Select></label>
        <label className="sort">Period: <Select value={String(days)} onChange={(e) => setDays(Number(e.target.value))}>{COMPARE_PERIODS.map((p) => <Select.Option key={p.days} value={String(p.days)}>{p.label}</Select.Option>)}</Select></label>
      </div>
      {error ? <p className="pnote" role="alert">⚠ The saved records could not be read{hidePrivate ? "" : `: ${error}`}.</p>
        : got?.key === key ? <CompareTable list={got.list} asked={paths.length} now={Math.floor(Date.now() / 1000)} by={by} tokens={tokens?.key === key ? tokens.t : null} /> : <p className="pnote" role="status">Reading the saved records…</p>}
      <Abilities />
    </section>
  );
}

export function CompareTable({ list, asked, now, by = "tool", tokens = null }: { list: Compared[]; asked: number; /** In seconds. */ now: number; by?: By; /** Null while they are read. */ tokens?: Tokens | null }) {
  const A = useAmounts();
  const model = by === "model";
  const used = tokensBy(tokens?.use ?? []);
  // which models only used tokens is itself read from the logs, but it is no amount
  const rows = model ? modelRows(list, used) : addUp(list);
  const tokenCell = (m: string | null) => (tokens === null ? "Reading…" : used.get(m) ? A.usage({ tokens: used.get(m) }) : "—");
  return (
    <div className="pnote">
      <p>What became of the changes that landed. This is not a ranking: the projects and the tasks differ.</p>
      {rows.length === 0 ? <p>No saved change in this period.</p> : (
        <table className="agents">
          <thead><tr><th>{model ? "Model" : "Tool"}</th>{model && <th>Tokens used</th>}<th>Changes landed</th><th>Through a pull request</th><th>Checks passed before landing</th><th>Broke a check after landing</th><th>Reviewed by another person</th><th>Your spot checks</th></tr></thead>
          <tbody>
            {rows.map((t) => (
              <tr key={t.tool ?? ""}>
                <th scope="row">{model ? t.tool ?? "No model named" : toolName(t.tool)}</th>
                {model && <td>{tokenCell(t.tool)}</td>}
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
      <ul className="muted small">{[...compareNotes(list, asked, now, by), ...(model && tokens ? tokenNotes(tokens) : [])].map((x) => <li key={x}>{x}</li>)}</ul>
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
