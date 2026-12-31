import { useState, type ComponentType } from "react";
import { ChevronDownIcon, ChevronRightIcon, HistoryIcon, HomeIcon, HubotIcon, OrganizationIcon, PulseIcon, RepoIcon, SidebarCollapseIcon, SidebarExpandIcon, StackIcon, ToolsIcon } from "@primer/octicons-react";

const MAIN = [["home", "Home"], ["org", "Organization"], ["program", "Program"], ["projects", "Projects"], ["live", "Live"]] as const;
/** Kept out of the way: each stays one click further on. */
const ADVANCED = [["agents", "Agents"], ["timeline", "Timeline"]] as const;
export type View = (typeof MAIN | typeof ADVANCED)[number][0];

const ICONS: Record<View, ComponentType> = { home: HomeIcon, org: OrganizationIcon, program: StackIcon, projects: RepoIcon, live: PulseIcon, agents: HubotIcon, timeline: HistoryIcon };

/** Where this window keeps the choice to fold the side bar to its icons. */
const FOLDED = "sidebar.folded";
const kept = (): boolean => { try { return localStorage.getItem(FOLDED) === "1"; } catch { return false; } };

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
  const [folded, setFolded] = useState(kept);
  const fold = () => { setFolded(!folded); try { localStorage.setItem(FOLDED, folded ? "0" : "1"); } catch { /* the choice lasts as long as the window */ } };
  // Open by itself while one of its pages is, until the toggle says otherwise.
  const advanced = opened ?? (current && ADVANCED.some(([key]) => key === view));
  const entry = ([key, label]: readonly [View, string]) => {
    const n = counts[key] ?? 0;
    const words = COUNTED[key];
    const said = n > 0 && words ? `${label}, ${n} ${words[n === 1 ? 0 : 1]}` : undefined;
    const Icon = ICONS[key];
    return (
      <button key={key} aria-current={current && view === key ? "page" : undefined} aria-label={said} title={said ?? (folded ? label : undefined)} onClick={() => onSelect(key)}>
        <Icon />
        <span className="navlabel">{label}</span>
        {n > 0 && <span className="navcount">{n}</span>}
      </button>
    );
  };
  return (
    <nav className={folded ? "side folded" : "side"} aria-label="View">
      <div className="brand">
        <span className="navlabel">Oratio Vibe</span>
        <button type="button" className="fold" aria-label={folded ? "Show the menu names" : "Fold the menu to icons"} title={folded ? "Show the menu names" : "Fold the menu to icons"} onClick={fold}>
          {folded ? <SidebarExpandIcon /> : <SidebarCollapseIcon />}
        </button>
      </div>
      {MAIN.filter(([key]) => key !== "live" || runnerOn || (current && view === "live")).map(entry)}
      <button type="button" className="morenav" aria-expanded={advanced} title={folded ? "Advanced" : undefined} onClick={() => setOpened(!advanced)}>
        <ToolsIcon />
        <span className="navlabel">Advanced</span>
        <span className="navmore" aria-hidden="true">{advanced ? <ChevronDownIcon /> : <ChevronRightIcon />}</span>
      </button>
      {advanced && ADVANCED.map(entry)}
    </nav>
  );
}
