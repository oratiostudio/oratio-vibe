import { useEffect, useState } from "react";
import { agoText, statusText, type Entry } from "../lib/cache";

/** How old what is shown is, whether it is being read again, and that a refresh failed. Only the last is announced. */
export function Freshness({ entry, onRefresh }: { entry: Entry<unknown>; onRefresh?: () => void }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  const { value, at, busy, asked, problem } = entry;
  const age = value !== undefined && at !== undefined ? agoText(at, Math.max(now, at)) : "";
  const status = statusText(entry);
  return (
    <div className="fresh small muted">
      {/* a read that was asked for is said by the status beside it */}
      <span>{age}{busy && !asked && `${age ? " · " : ""}updating…`}</span>
      <span role="status">{problem && status && !(busy && asked) ? "⚠ " : ""}{status}</span>
      {/* aria-disabled, not disabled: a disabled button drops the keyboard's focus */}
      {onRefresh && <button type="button" className="act" aria-disabled={busy} onClick={() => { if (!busy) onRefresh(); }}>Refresh</button>}
    </div>
  );
}
