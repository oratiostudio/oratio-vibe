import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { changeTalk, dockOpen, NEW_TALK, talkFor, turnedOff, type Talks, type Talking } from "./lib/chat";
import { BaseStyles, Button, Flash, IconButton, SegmentedControl, TextInput, ThemeProvider } from "@primer/react";
import { DeviceDesktopIcon, FileDirectoryIcon, CommentDiscussionIcon, GearIcon, MoonIcon, SearchIcon, SunIcon } from "@primer/octicons-react";
import { api, isDesktop } from "./lib/api";
import { pages } from "./lib/cache";
import { useTheme, type ThemeChoice } from "./lib/theme";
import { useProjects } from "./lib/useProjects";
import { useProgrammes } from "./lib/useProgrammes";
import { applyHolds } from "./lib/programme";
import { waitText } from "./lib/checks";
import { useAmounts } from "./lib/amounts";
import type { Project } from "./lib/types";
import { Home } from "./components/Home";
import { Programmes } from "./components/Programmes";
import { ProjectList } from "./components/ProjectList";
import { AiDraftsDialog, AiDraftsNote } from "./components/AiDrafts";
import { NewProject } from "./components/NewProject";
import type { AiDraft } from "./lib/aiDrafts";
import { useAiDrafts } from "./lib/useAiDrafts";
import type { Pick } from "./lib/homeFilter";
import { ProjectView } from "./components/ProjectView";
import { Settings } from "./components/Settings";
import { OrgView } from "./components/OrgView";
import { AgentsView } from "./components/AgentsView";
import { TimelineView } from "./components/TimelineView";
import { LiveView } from "./components/LiveView";
import { Sidebar, type View } from "./components/Sidebar";
import { allRead, homeNeeds, needCount } from "./lib/needs";
import { Paused, setShown } from "./lib/useCached";
import { groupByOrg } from "./lib/org";
import { useHidePrivate } from "./lib/hidePrivate";
import { useRunnerOn } from "./lib/useRunnerOn";
import { useLinks, warningsFor } from "./lib/useLinks";
import { useRemote, withRemote } from "./lib/useRemote";

const THEMES: ThemeChoice[] = ["system", "light", "dark"];

export default function App() {
  const { choice, setChoice, tick } = useTheme();
  const r = useProjects();
  const [open, setOpen] = useState<{ path: string; item?: string; add?: string[] } | null>(null);
  const slot = open ? r.slots[open.path] : undefined;
  const [draft, setDraft] = useState<string | null>(null);
  const programmes = useProgrammes();
  const amounts = useAmounts();
  const hidePrivate = useHidePrivate();
  useEffect(() => {
    let live = true;
    let stop = () => {};
    api.onShown(setShown).then((f) => { if (live) stop = f; else f(); }, () => {});
    return () => { live = false; stop(); };
  }, []);
  const main = useRef<HTMLElement>(null);
  const remote = useRemote(r.slots, r.useGh, r.scanning, r.githubWait !== null, r.paused, r.clicks);
  const orgSlots = useMemo(() => withRemote(r.slots, remote.projects), [r.slots, remote.projects]);
  const links = useLinks(orgSlots);
  const [view, setView] = useState<View>("home");
  const [pick, setPick] = useState<Pick | null>(null);
  // the chat keeps its conversations while the app is open; nothing saves them
  const homeTalk = useState(NEW_TALK);
  const [talks, setTalks] = useState<Talks>({});
  const changeProjectTalk = useCallback((path: string, change: (t: Talking) => Talking) => setTalks((m) => changeTalk(m, path, change)), []);
  const chatOff = (path: string) => {
    setTalks((m) => turnedOff(m, NEW_TALK, path).talks);
    homeTalk[1]((h) => turnedOff({}, h, path).home);
  };
  const [dockChoice, setDockChoice] = useState<boolean | null>(null);
  // the group whose projects are shown, set from Program; the menu entry always shows every project
  const [group, setGroup] = useState<string | null>(null);
  const [settings, setSettings] = useState(false);
  // asked again on each move between pages, so turning the runner on or off shows without a restart
  const runnerOn = useRunnerOn(`${view} ${settings} ${open?.path ?? ""}`);
  const [creating, setCreating] = useState(false);
  /** What AI tools drafted, the list of it, and the draft that New project starts from. */
  const drafts = useAiDrafts();
  const [listing, setListing] = useState(false);
  const [idea, setIdea] = useState<AiDraft>();
  const showDrafts = () => { void drafts.read(); setListing(true); };
  const endNew = () => { setCreating(false); setIdea(undefined); void drafts.read(); };
  const { unreadable, skipped, state: remoteAsked } = remote;
  const counts = useMemo(() => {
    const projects = Object.values(orgSlots).flatMap((s) => (s.data ? [s.data] : []));
    const whole = allRead({
      projects, scanning: r.scanning, missing: Object.entries(r.slots).filter(([path, s]) => !s.data || r.notes[path]?.error).length + unreadable + skipped + (r.failed ? 1 : 0),
      useGh: r.useGh, paused: r.paused, remote: !!remoteAsked, work: r.work, desktop: isDesktop,
    });
    return { whole, home: needCount(homeNeeds(projects, r.work)), org: groupByOrg(projects).length, program: programmes.list.length, projects: Object.keys(r.slots).length };
  }, [orgSlots, programmes.list, r.slots, r.notes, r.work, r.scanning, r.failed, r.useGh, r.paused, unreadable, skipped, remoteAsked]);
  useEffect(() => { api.needs(counts.home, counts.whole).catch(() => {}); }, [counts.home, counts.whole]);

  // `depends on <project>: <item>` holds an item while the other project's item is open. Only projects in the same programme count.
  // While they are worked out again after an update, the page keeps the project as it was: a held item must not look ready in between.
  const [held, setHeld] = useState<{ p: Project; base: Project; key: string } | null>(null);
  const base = slot?.data;
  useEffect(() => {
    if (!base) { setHeld(null); return; }
    const mates = programmes.list.filter((g) => g.projects.includes(base.path)).flatMap((g) => g.projects);
    const others = [...new Set(mates)].filter((x) => x !== base.path).flatMap((x) => (r.slots[x]?.data ? [r.slots[x].data!] : []));
    if (!others.length) { setHeld(null); return; }
    let live = true;
    api.crossHolds(base, others).then((h) => {
      const key = JSON.stringify(h);
      if (live) setHeld((was) => (was?.base === base && was.key === key ? was : { p: applyHolds(base, h), base, key }));
    }, () => live && setHeld(null));
    return () => { live = false; };
  }, [base, programmes.list, r.slots]);

  const commitRoot = (v: string) => { setDraft(null); if (!v) return; if (v !== r.root) pages.clear(); setOpen(null); void r.scan(v); };
  const shown = open?.path ?? null;
  useEffect(() => { api.watchScreen(shown).catch(() => {}); }, [shown]);

  const onProject = !!(open && slot?.data);
  // the panel is for a checked-out project's page and for Home with something to ask about
  const dockable = isDesktop && !hidePrivate.hidden && !settings && !(r.unread && view !== "live")
    && (onProject ? !slot!.data!.remoteOnly : !open && view === "home" && counts.projects > 0);
  const docked = dockable && dockOpen(dockChoice, onProject, window.innerWidth);

  return (
    <ThemeProvider colorMode={choice === "system" ? "auto" : choice === "light" ? "day" : "night"}>
      <BaseStyles>
        <div className="app">
          <Sidebar view={view} current={!settings && !(open && slot?.data)} counts={counts} runnerOn={runnerOn} onSelect={(v) => { setSettings(false); setOpen(null); setGroup(null); setView(v); }} />
          <div className="content">
          <header className="header">
            <div className="rootbox">
              <TextInput
                aria-label="Folder to scan" block leadingVisual={FileDirectoryIcon} value={draft ?? r.root} spellCheck={false} placeholder="Folder to scan"
                onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") commitRoot((draft ?? r.root).trim()); }}
              />
              <Button disabled={!isDesktop} title={isDesktop ? undefined : "Choosing a folder needs the desktop app. Type the path here instead."} onClick={async () => { const f = await api.pickFolder(); if (f) commitRoot(f); }}>Browse…</Button>
              <Button variant="primary" leadingVisual={SearchIcon} disabled={r.scanning} onClick={() => commitRoot((draft ?? r.root).trim())}>{r.scanning ? "Scanning…" : "Scan"}</Button>
            </div>
            <span className="spacer" />
            <div className="themebox">
            {dockable && <Button leadingVisual={CommentDiscussionIcon} aria-pressed={docked} onClick={() => setDockChoice(!docked)}>Chat</Button>}
            <IconButton icon={GearIcon} aria-label="Settings" aria-current={settings ? "page" : undefined} variant={settings ? "default" : "invisible"} onClick={() => setSettings(true)} />
            <SegmentedControl aria-label="Color theme" onChange={(i) => setChoice(THEMES[i])}>
              <SegmentedControl.Button selected={choice === "system"} leadingVisual={DeviceDesktopIcon}>System</SegmentedControl.Button>
              <SegmentedControl.Button selected={choice === "light"} leadingVisual={SunIcon}>Light</SegmentedControl.Button>
              <SegmentedControl.Button selected={choice === "dark"} leadingVisual={MoonIcon}>Dark</SegmentedControl.Button>
            </SegmentedControl>
            </div>
          </header>
          <main className="main" ref={main} tabIndex={-1}>
            {r.error && <Flash variant="danger">{r.error}</Flash>}
            <div role="status">
              {r.paused && <Flash className="paused"><span>Reading is paused: nothing here is read by itself. Scan and Refresh still work.</span><Button onClick={() => { main.current?.focus(); void r.resume(); }}>Resume</Button></Flash>}
            </div>
            <p className="muted small" role="status">{r.githubWait !== null && waitText(r.githubWait)}</p>
            <Paused.Provider value={r.paused}>
            {settings ? (
              <Settings useGh={r.useGh} canGh={!!r.root} hideAmounts={amounts.hidden} hidePrivate={hidePrivate.hidden}
                onGh={(on) => { pages.clear(); void r.setUseGh(on); }} onAmounts={amounts.setHidden} onPrivate={hidePrivate.setHidden} />
            ) : r.unread && view !== "live" ? (
              <div className="empty">Nothing was read since the app was opened, because reading is paused. Scan reads everything once.</div>
            ) : open && slot?.data ? (
              <ProjectView key={open.path} chat={docked ? [talkFor(talks, open.path), (change) => changeProjectTalk(open.path, change)] : undefined} onChatOff={chatOff} warnings={warningsFor(links, slot.data)} p={held && held.p.path === slot.data.path ? held.p : slot.data} note={r.notes[open.path]} work={r.work} initialItem={open.item} initialAdd={open.add} loading={!!slot.loading} useGh={r.useGh} hidePrivate={hidePrivate.hidden} onBack={() => setOpen(null)} onRefresh={() => { void r.refresh(open.path).then(() => pages.expire(open.path)); }} />
            ) : view === "org" ? (
              <OrgView slots={orgSlots} groups={programmes.list} scanning={r.scanning} onShowGroup={(name) => { setGroup(name); setView("projects"); }} remote={remote} useGh={r.useGh} links={links} themeTick={tick} hidePrivate={hidePrivate.hidden} onOpen={(path) => setOpen({ path })} />
            ) : view === "program" ? (
              <Programmes useGh={r.useGh} slots={r.slots} notes={r.notes} work={r.work} links={links} list={programmes.list} error={programmes.error} hidePrivate={hidePrivate.hidden} onSave={programmes.save} onShow={(name) => { setGroup(name); setView("projects"); }} onOpen={(path) => setOpen({ path })} />
            ) : view === "projects" ? (
              <ProjectList onAnswered={(path) => { void r.refresh(path).then(() => pages.expire(path)); }} hidePrivate={hidePrivate.hidden} slots={r.slots} notes={r.notes} work={r.work} groups={programmes.list} group={group} scanning={r.scanning} links={links} onShowAll={() => setGroup(null)} onNew={() => setCreating(true)} onDrafts={showDrafts} onOpen={(path) => setOpen({ path })} />
            ) : view === "timeline" ? (
              <TimelineView slots={r.slots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
            ) : view === "live" ? (
              <LiveView slots={orgSlots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
            ) : view === "agents" ? (
              <AgentsView slots={r.slots} useGh={r.useGh} hidePrivate={hidePrivate.hidden} />
            ) : (
              <Home chat={homeTalk} chatDocked={docked} onChatOff={chatOff} onAnswered={(path) => { void r.refresh(path).then(() => pages.expire(path)); }} drafts={<AiDraftsNote state={drafts.state} hidePrivate={hidePrivate.hidden} onOpen={showDrafts} />} paused={r.paused} notes={r.notes} work={r.work} pick={pick} onPick={setPick} needSlots={orgSlots} remoteMissed={remote.unreadable + remote.skipped} remoteState={remote.state} useGh={r.useGh} hidePrivate={hidePrivate.hidden} slots={r.slots} scanning={r.scanning} programmes={programmes} onOpen={(path, item) => setOpen({ path, item })} />
            )}
            </Paused.Provider>
            {/* the new files show after everything was read again; the page opens when that has the project */}
            {listing && drafts.state && <AiDraftsDialog shown={(path) => !!r.slots[path]?.data} state={drafts.state} hidePrivate={hidePrivate.hidden} onChange={drafts.set} onReview={(d) => { setListing(false); setIdea(d); setCreating(true); }} onAdd={(d) => { setListing(false); setOpen({ path: d.project!, add: d.items }); }} onClose={() => setListing(false)} />}
            {creating && <NewProject idea={idea} hidePrivate={hidePrivate.hidden} onClose={endNew} onOpen={(path) => { endNew(); if (r.root) void r.scan(r.root); setOpen({ path }); }} />}
          </main>
          </div>
        </div>
      </BaseStyles>
    </ThemeProvider>
  );
}
