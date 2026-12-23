const VIEWS = [["home", "Home"], ["org", "Organization"], ["program", "Program"], ["projects", "Projects"], ["live", "Live"], ["agents", "Agents"], ["timeline", "Timeline"]] as const;
export type View = (typeof VIEWS)[number][0];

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
  onSelect: (view: View) => void;
}

export function Sidebar({ view, current, counts, onSelect }: Props) {
  return (
    <nav className="side" aria-label="View">
      <div className="brand">Oratio Vibe</div>
      {VIEWS.map(([key, label]) => {
        const n = counts[key] ?? 0;
        const words = COUNTED[key];
        const said = n > 0 && words ? `${label}, ${n} ${words[n === 1 ? 0 : 1]}` : undefined;
        return (
          <button key={key} aria-current={current && view === key ? "page" : undefined} aria-label={said} title={said} onClick={() => onSelect(key)}>
            <span>{label}</span>
            {n > 0 && <span className="navcount">{n}</span>}
          </button>
        );
      })}
    </nav>
  );
}
