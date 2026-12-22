import type { AuditRecord } from "../lib/types";
import { stateMark } from "../lib/live";

/** The runner's audit log, newest first: who was changed, how, and what state that left. */
export function AuditLog({ entries, truncated, masked }: { entries: AuditRecord[]; truncated: boolean; masked: (repository: string) => boolean }) {
  if (!entries.length) return <p className="muted small">No changes recorded yet.</p>;
  return (
    <>
      <table className="agents">
        <thead>
          <tr><th>When</th><th>Action</th><th>Job</th><th>Repository</th><th>State after</th><th>Reason</th></tr>
        </thead>
        <tbody>
          {entries.map((e) => {
            const mark = e.state === null ? null : stateMark(e.state);
            return (
              <tr key={e.id}>
                <td><time dateTime={new Date(e.at * 1000).toISOString()}>{new Date(e.at * 1000).toLocaleString()}</time></td>
                <td>{e.action}</td>
                <td>{e.job ?? "–"}</td>
                <td>{e.repository === null ? "all" : <>{e.repository}{masked(e.repository) && " · 🔒"}</>}</td>
                <td>{mark ? <span className="verdict" data-tone={mark.tone}><span aria-hidden="true">{mark.glyph}</span> {mark.word}</span> : "–"}</td>
                <td>{e.reason ?? ""}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {truncated && <p className="muted small">Older entries are not shown.</p>}
    </>
  );
}
