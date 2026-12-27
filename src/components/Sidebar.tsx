import { useState } from "react";

const MAIN = [["home", "Home"], ["org", "Organization"], ["program", "Program"], ["projects", "Projects"], ["live", "Live"]] as const;
/** Kept out of the way: each stays one click further on. */
const ADVANCED = [["agents", "Agents"], ["timeline", "Timeline"]] as const;
export type View = (typeof MAIN | typeof ADVANCED)[number][0];

/** What a count stands for, for screen readers and the tooltip. */
const COUNTED: Partial<Record<View, [string, string]>> = {
  home: ["thing needs you", "things need you"], org: ["organization", "organizations"], program: ["project group", "project groups"], projects: ["project", "projects"],
};

interface Props {
  view: View;
  /** False while a project is open: no entry is the current page then. */
  current: boolean;
  /** A missing or zero count is not shown, so nothing is claimed before the data is read. */
  counts: Partial<Record<View, number>>;
  /** Live is offered only while the background runner is on. */
  runnerOn: boolean;
  onSelect: (view: View) => void;
}

export function Sidebar({ view, current, counts, runnerOn, onSelect }: Props) {
  const [opened, setOpened] = useState<boolean | null>(null);
  // Open by itself while one of its pages is, until the toggle says otherwise.
  const advanced = opened ?? (current && ADVANCED.some(([key]) => key === view));
  const entry = ([key, label]: readonly [View, string]) => {
    const n = counts[key] ?? 0;
    const words = COUNTED[key];
    const said = n > 0 && words ? `${label}, ${n} ${words[n === 1 ? 0 : 1]}` : undefined;
    return (
      <button key={key} aria-current={current && view === key ? "page" : undefined} aria-label={said} title={said} onClick={() => onSelect(key)}>
        <span>{label}</span>
        {n > 0 && <span className="navcount">{n}</span>}
      </button>
    );
  };
  return (
    <nav className="side" aria-label="View">
      <div className="brand">Oratio Vibe</div>
      {MAIN.filter(([key]) => key !== "live" || runnerOn || (current && view === "live")).map(entry)}
      <button type="button" className="morenav" aria-expanded={advanced} onClick={() => setOpened(!advanced)}>
        <span>Advanced</span><span aria-hidden="true">{advanced ? "▾" : "▸"}</span>
      </button>
      {advanced && ADVANCED.map(entry)}
    </nav>
  );
}
