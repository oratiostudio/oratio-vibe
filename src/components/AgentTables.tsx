import type { RepoActivity } from "../lib/types";
import { AGENT_NAMES, CONFIDENCE, leadTime, rollUp, shownPull, sourceNote } from "../lib/agents";

import { privacyLabel } from "../lib/org";
import type { Visibility } from "../lib/types";
export interface AgentRepo { path: string; project: string; private: boolean; visibility?: Visibility; activity?: RepoActivity; error?: string }

function Confidence({ level }: { level: keyof typeof CONFIDENCE }) {
  const c = CONFIDENCE[level];
  return <span className="verdict" data-tone={c.tone}><span aria-hidden="true">{c.glyph}</span> {c.word}</span>;
}

const unknownText = (u: RepoActivity["unknown"]) => `pull requests ${u.pulls}, commits ${u.commits}, branches ${u.branches}`;

/** The org's agents, then each repository with its pull requests. Plain elements only, so it renders in a test. */
export function AgentTables({ repos, hidePrivate }: { repos: AgentRepo[]; hidePrivate: boolean }) {
  const read = repos.flatMap((r) => (r.activity ? [{ project: r.project, activity: r.activity }] : []));
  const org = rollUp(read);
  return (
    <>
      {org.length === 0 ? (
        <p className="muted small">No signs of AI agents found. That means unknown, not that a person did the work.</p>
      ) : (
        <table className="agents">
          <caption className="h3">Agents in this organization</caption>
          <thead>
            <tr><th>Agent</th><th>Role</th><th>Repositories</th><th>PRs opened</th><th>Merged</th><th>Abandoned</th><th>Commits</th><th>Items delivered</th></tr>
          </thead>
          <tbody>
            {org.map((a) => (
              <tr key={a.agent}>
                <th scope="row">{AGENT_NAMES[a.agent]}</th>
                <td>{a.role === "authored" ? "Authored" : "Involved only"} · <Confidence level={a.confidence} /></td>
                <td>{a.repositories.join(", ")}</td>
                <td>{a.pullsOpened}</td><td>{a.pullsMerged}</td><td>{a.pullsAbandoned}</td><td>{a.commits}</td><td>{a.itemsDelivered}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {repos.map((r) => {
        const masked = hidePrivate && r.private;
        const a = r.activity;
        const note = a && sourceNote(a);
        return (
          <details className="band" key={r.path} open={!!a && a.agents.length > 0}>
            <summary><b>{r.project}</b>{r.private && <> · 🔒 {privacyLabel(r.visibility ?? "private")}</>}{!a && !r.error && <span className="muted"> · reading…</span>}</summary>
            {r.error && <p className="small">⚠ {masked ? "Could not be read" : r.error}</p>}
            {note && <p className="muted small">⚠ {note}</p>}
            {a && a.agents.length > 0 && (
              <table className="agents">
                <thead>
                  <tr><th>Agent</th><th>Role</th><th>PRs opened</th><th>Open</th><th>Merged</th><th>Abandoned</th><th>Reviewed or helped</th><th>Commits</th><th>Branches without a PR</th><th>Median time to merge</th><th>Items delivered</th></tr>
                </thead>
                <tbody>
                  {a.agents.map((s) => (
                    <tr key={s.agent}>
                      <th scope="row">{AGENT_NAMES[s.agent]}</th>
                      <td>{s.role === "authored" ? "Authored" : "Involved only"} · <Confidence level={s.confidence} /></td>
                      <td>{s.pullsOpened}</td><td>{s.pullsOpen}</td><td>{s.pullsMerged}</td><td>{s.pullsAbandoned}</td><td>{s.pullsInvolved}</td>
                      <td>{s.commits}</td><td>{s.branches}</td><td>{leadTime(s.leadTimeSecs)}</td><td>{s.itemsDelivered}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {a && <p className="muted small">Unknown (no sign of an AI agent): {unknownText(a.unknown)}.{a.conflicts > 0 && ` ${a.conflicts} records name more than one author.`}</p>}
            {a && a.pulls.some((p) => p.agents.length > 0) && (
              <ul className="links small">
                {a.pulls.filter((p) => p.agents.length > 0).map((p) => (
                  <li key={p.number}>
                    {shownPull(p, masked)} · {p.state}
                    {p.agents.map((x) => (
                      <span key={x.agent}> · {AGENT_NAMES[x.agent]} {x.role === "authored" ? "authored" : "involved"}, <Confidence level={x.confidence} /></span>
                    ))}
                    {p.conflict && <span> · ⚠ more than one author</span>}
                    {!p.commitsRead && <span className="muted"> · commits not read</span>}
                  </li>
                ))}
              </ul>
            )}
          </details>
        );
      })}
    </>
  );
}
