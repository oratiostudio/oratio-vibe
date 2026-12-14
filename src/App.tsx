import { useState } from "react";
import { BaseStyles, Button, Checkbox, Flash, FormControl, SegmentedControl, TextInput, ThemeProvider } from "@primer/react";
import { DeviceDesktopIcon, FileDirectoryIcon, MoonIcon, ProjectRoadmapIcon, SearchIcon, SunIcon } from "@primer/octicons-react";
import { api, isDesktop } from "./lib/api";
import { useTheme, type ThemeChoice } from "./lib/theme";
import { useProjects } from "./lib/useProjects";
import { Home } from "./components/Home";
import { ProjectView } from "./components/ProjectView";

const THEMES: ThemeChoice[] = ["system", "light", "dark"];

export default function App() {
  const { choice, setChoice, tick } = useTheme();
  const r = useProjects();
  const [open, setOpen] = useState<{ path: string; item?: string } | null>(null);
  const slot = open ? r.slots[open.path] : undefined;
  const [draft, setDraft] = useState<string | null>(null);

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
              <ProjectView key={open.path} p={slot.data} themeTick={tick} initialItem={open.item} loading={!!slot.loading} useGh={r.useGh} onBack={() => setOpen(null)} onRefresh={() => r.refresh(open.path)} />
            ) : (
              <Home slots={r.slots} scanning={r.scanning} onOpen={(path, item) => setOpen({ path, item })} />
            )}
          </main>
        </div>
      </BaseStyles>
    </ThemeProvider>
  );
}
