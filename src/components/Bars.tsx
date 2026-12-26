export type Tone = "wait" | "review" | "stop" | "go" | "rest";
export interface BarPart { tone: Tone; count: number; /** "3 blocked": for the tooltip and the screen reader. */ words: string }
export interface BarRow { key: string; label: string; parts: BarPart[]; /** What a click opens, for the screen reader. */ opens: string }

/** Labelled bars on one scale. The number is always printed, and a click opens what is behind the bar. */
export function Bars({ label, rows, onPick }: { label: string; rows: BarRow[]; onPick: (key: string) => void }) {
  const sum = (r: BarRow) => r.parts.reduce((n, p) => n + p.count, 0);
  const most = Math.max(1, ...rows.map(sum));
  return (
    <ul className="bars" aria-label={label}>
      {rows.map((r) => {
        const parts = r.parts.filter((p) => p.count > 0);
        const words = parts.map((p) => p.words).join(", ");
        return (
          <li key={r.key}>
            <button type="button" className="barrow" title={words} aria-label={`${r.label}: ${words}. ${r.opens}`} onClick={() => onPick(r.key)}>
              <span className="barname">{r.label}</span>
              <span className="track" aria-hidden="true">{parts.map((p) => <i key={p.words} className={`t-${p.tone}`} style={{ width: `${(p.count / most) * 100}%` }} />)}</span>
              <b>{sum(r)}</b>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
