import { useEffect, useState } from "react";
import { Checkbox } from "@primer/react";
import { api } from "../lib/api";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The opt-in rules for Claude sessions this app starts, with the file that is passed. */
export function SessionGuard({ path }: { path: string }) {
  const [view, setView] = useState<{ on: boolean; preview: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const read = () => api.sessionGuard(path).then(setView, (e) => setError(message(e)));
  useEffect(() => { void read(); }, [path]);
  const set = (on: boolean) => {
    setError(null);
    api.setSessionGuard(path, on).then(read, (e) => setError(message(e)));
  };
  return (
    <section className="panel" aria-label="Session guard">
      <div className="ph"><h2>Guard for sessions started here</h2></div>
      <p className="pnote">
        Claude Code sessions that this app starts in a terminal are refused a push to the default branch and a pull request merge, and ask before changing common CI, dependency and test files. The rules below are the whole list.
      </p>
      <p className="pnote" role="note">
        ⚠ These rules can be bypassed: they match how a command is written. They cover only Claude sessions started by this app, not the Claude desktop app, the other coding tools or sessions you start yourself. They are not protection on GitHub.
      </p>
      {view && (
        <>
          <p className="pnote"><label><Checkbox checked={view.on} onChange={(e) => set(e.target.checked)} /> Start sessions for this project with these rules</label></p>
          <details className="hmore">
            <summary>The rules that are passed</summary>
            <pre className="lead-text">{view.preview}</pre>
          </details>
        </>
      )}
      {error && <p className="pnote small" role="alert">⚠ {error}</p>}
    </section>
  );
}
