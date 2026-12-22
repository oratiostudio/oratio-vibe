import { useEffect, useMemo, useState } from "react";
import { BaseStyles, Button, Checkbox, Flash, FormControl, SegmentedControl, TextInput, ThemeProvider } from "@primer/react";
import { DeviceDesktopIcon, FileDirectoryIcon, MoonIcon, ProjectRoadmapIcon, SearchIcon, SunIcon } from "@primer/octicons-react";
import { api, isDesktop } from "./lib/api";
import { useTheme, type ThemeChoice } from "./lib/theme";
import { useProjects } from "./lib/useProjects";
import { useProgrammes } from "./lib/useProgrammes";
import { applyHolds } from "./lib/programme";
import { useAmounts } from "./lib/amounts";
import type { Project } from "./lib/types";
import { Home } from "./components/Home";
import { ProjectView } from "./components/ProjectView";
import { OrgView } from "./components/OrgView";
import { AgentsView } from "./components/AgentsView";
import { TimelineView } from "./components/TimelineView";
import { LiveView } from "./components/LiveView";
import { useHidePrivate } from "./lib/hidePrivate";
import { useLinks, warningsFor } from "./lib/useLinks";
import { useRemote, withRemote } from "./lib/useRemote";

const THEMES: ThemeChoice[] = ["system", "light", "dark"];

export default function App() {
  const { choice, setChoice, tick } = useTheme();
  const r = useProjects();
  const [open, setOpen] = useState<{ path: string; item?: string } | null>(null);
  const slot = open ? r.slots[open.path] : undefined;
  const [draft, setDraft] = useState<string | null>(null);
  const programmes = useProgrammes();
  const amounts = useAmounts();
  const hidePrivate = useHidePrivate();
  const remote = useRemote(r.slots, r.useGh, r.scanning);
  const orgSlots = useMemo(() => withRemote(r.slots, remote.projects), [r.slots, remote.projects]);
  const links = useLinks(orgSlots);
  const [view, setView] = useState<View>("projects");

  // `depends on <project>: <item>` holds an item while the other project's item is open. Only projects in the same programme count.
  const [held, setHeld] = useState<Project | null>(null);
  const base = slot?.data;
  useEffect(() => {
    setHeld(null);
    if (!base) return;
    const mates = programmes.list.filter((g) => g.projects.includes(base.path)).flatMap((g) => g.projects);
    const others = [...new Set(mates)].filter((x) => x !== base.path).flatMap((x) => (r.slots[x]?.data ? [r.slots[x].data!] : []));
    if (!others.length) return;
    let live = true;
    api.crossHolds(base, others).then((h) => live && setHeld(applyHolds(base, h)), () => {});
    return () => { live = false; };
  }, [base, programmes.list, r.slots]);

  const commitRoot = (v: string) => { setDraft(null); if (!v) return; r.setRoot(v); setOpen(null); r.rescan(v); };

  return (
    <ThemeProvider colorMode={choice === "system" ? "auto" : choice === "light" ? "day" : "night"}>
      <BaseStyles>
        <div className="app">
          <header className="header">
            <h1><ProjectRoadmapIcon size={20} /> Project Explorer</h1>
            <div className="rootbox">
              <TextInput
                aria-label="Folder to scan" block leadingVisual={FileDirectoryIcon} value={draft ?? r.root} spellCheck={false} placeholder="Folder to scan"
                onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") commitRoot((draft ?? r.root).trim()); }}
              />
              {isDesktop && <Button onClick={async () => { const f = await api.pickFolder(); if (f) commitRoot(f); }}>Browse…</Button>}
              <Button variant="primary" leadingVisual={SearchIcon} disabled={r.scanning} onClick={() => commitRoot((draft ?? r.root).trim())}>{r.scanning ? "Scanning…" : "Scan"}</Button>
            </div>
            <FormControl layout="horizontal">
              <Checkbox checked={r.useGh} onChange={(e) => r.setUseGh(e.target.checked)} />
              <FormControl.Label>GitHub PRs</FormControl.Label>
            </FormControl>
            <FormControl layout="horizontal">
              <Checkbox checked={amounts.hidden} onChange={(e) => amounts.setHidden(e.target.checked)} />
              <FormControl.Label>Hide amounts</FormControl.Label>
            </FormControl>
            <FormControl layout="horizontal">
              <Checkbox checked={hidePrivate.hidden} onChange={(e) => hidePrivate.setHidden(e.target.checked)} />
              <FormControl.Label>Hide private</FormControl.Label>
            </FormControl>
            <span className="spacer" />
            <SegmentedControl aria-label="Color theme" onChange={(i) => setChoice(THEMES[i])}>
              <SegmentedControl.Button selected={choice === "system"} leadingVisual={DeviceDesktopIcon}>System</SegmentedControl.Button>
              <SegmentedControl.Button selected={choice === "light"} leadingVisual={SunIcon}>Light</SegmentedControl.Button>
              <SegmentedControl.Button selected={choice === "dark"} leadingVisual={MoonIcon}>Dark</SegmentedControl.Button>
            </SegmentedControl>
          </header>
          <main className="main">
            {r.error && <Flash variant="danger">{r.error}</Flash>}
            {open && slot?.data ? (
              <ProjectView key={open.path} warnings={warningsFor(links, slot.data)} p={held && held.path === slot.data.path ? held : slot.data} themeTick={tick} initialItem={open.item} loading={!!slot.loading} useGh={r.useGh} onBack={() => setOpen(null)} onRefresh={() => r.refresh(open.path)} />
            ) : view === "org" ? (
              <>
                <ViewSwitch view={view} setView={setView} />
                <OrgView slots={orgSlots} remote={remote} useGh={r.useGh} links={links} themeTick={tick} hidePrivate={hidePrivate.hidden} onOpen={(path, item) => setOpen({ path, item })} />
              </>
            ) : view === "timeline" ? (
              <>
                <ViewSwitch view={view} setView={setView} />
                <TimelineView slots={r.slots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
              </>
            ) : view === "live" ? (
              <>
                <ViewSwitch view={view} setView={setView} />
                <LiveView slots={orgSlots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
              </>
            ) : view === "agents" ? (
              <>
                <ViewSwitch view={view} setView={setView} />
                <AgentsView slots={r.slots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
              </>
            ) : (
              <><ViewSwitch view={view} setView={setView} /><Home needSlots={orgSlots} remoteMissed={remote.unreadable + remote.skipped} useGh={r.useGh} links={links} hidePrivate={hidePrivate.hidden} slots={r.slots} scanning={r.scanning} programmes={programmes} onOpen={(path, item) => setOpen({ path, item })} /></>
            )}
          </main>
        </div>
      </BaseStyles>
    </ThemeProvider>
  );
}

const VIEWS = ["projects", "org", "live", "agents", "timeline"] as const;
type View = (typeof VIEWS)[number];

function ViewSwitch({ view, setView }: { view: View; setView: (v: View) => void }) {
  return (
    <SegmentedControl aria-label="View" onChange={(i) => setView(VIEWS[i])}>
      <SegmentedControl.Button selected={view === "projects"}>Projects</SegmentedControl.Button>
      <SegmentedControl.Button selected={view === "org"}>Organization</SegmentedControl.Button>
      <SegmentedControl.Button selected={view === "live"}>Live</SegmentedControl.Button>
      <SegmentedControl.Button selected={view === "agents"}>Agents</SegmentedControl.Button>
      <SegmentedControl.Button selected={view === "timeline"}>Timeline</SegmentedControl.Button>
    </SegmentedControl>
  );
}
