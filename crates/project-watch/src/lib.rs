//! The watcher behind pages that update by themselves (docs/specs/always-on.md, section 5). It looks at each project now and
//! then, scans one only when something differs, and tells the window what is new. It reads repositories through
//! `project-core`. All it writes is in the app's data folder: what it has seen of each repository on GitHub, and the record of
//! what landed.
//!
//! What it holds is for display. Approving a run, the hand-off and cleanup read for themselves.

pub mod pace;
pub mod work;

use pace::{after_failures, pace, Facts, Times};
use project_core::events::FeedState;
use project_core::github_watch::{self, Answer, Ask, Look};
use project_core::keep_up::{self, Head, Kept};
use project_core::scan::{scan_with, Github, GithubFacts, UNREAD};
use project_core::settings::Settings;
use project_core::visibility::github_repo;
use project_core::{changes, discover, sessions, Found, Project};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use work::{runner_status, Listed, Status, Work};

/// Something the owner waits for: how often it was asked for, and up to which of those it was answered. An answer counts only for
/// what was asked before it was begun.
#[derive(Clone, Copy, Default)]
struct Wanted {
    asked: u64,
    answered: u64,
    /// The last of `asked` that was the owner's. Only that is read in a pause.
    owner: u64,
}

impl Wanted {
    fn open(self) -> bool {
        self.answered < self.asked
    }

    fn ask(&mut self, owner: bool) {
        self.asked += 1;
        if owner {
            self.owner = self.asked;
        }
    }

    /// The owner waits for it.
    fn owed(self) -> bool {
        self.answered < self.owner
    }
}

/// Looks at projects that run at once, and questions to GitHub that do.
const LOOKS: usize = 4;
const QUESTIONS: usize = 4;
/// How long a refresh waits for its answer: longer than the limits of the queries it is made of.
const REFRESH: Duration = Duration::from_secs(180);
const REFRESH_WORK: Duration = Duration::from_secs(20);

/// The projects in the watched folder.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct List {
    /// Raised by every change of the folder or the switch: anything older is about another set of projects.
    pub generation: u64,
    pub root: String,
    pub use_gh: bool,
    /// `None` until the folder was searched.
    pub found: Option<Vec<Found>>,
    /// Why the last search failed. `found` is then from an earlier one.
    pub error: Option<String>,
    /// GitHub is not asked by itself until then, in milliseconds: it said so, or little of its hourly limit is left.
    pub github_wait: Option<i64>,
    /// Nothing is read by itself; what the owner asks for is.
    pub paused: bool,
    /// The folder is searched, or will be.
    pub searching: bool,
}

/// What is known of one project.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub generation: u64,
    pub path: String,
    /// Absent when it is as in the update before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    /// Why the last look failed. The project is then from an earlier one.
    pub error: Option<String>,
    /// When a look last succeeded, in milliseconds; kept up to date only while `error` is set.
    pub read_at: Option<i64>,
    /// Something was asked for by the owner, or was never read, and has not come.
    pub waiting: bool,
    /// When GitHub last answered in full.
    pub github_at: Option<i64>,
    pub github_error: Option<String>,
    /// Checks, the default branch and new merges. `None` until they were read, and while GitHub is off.
    pub github: Option<Look>,
    /// When what landed was last saved by itself, in milliseconds.
    pub recorded_at: Option<i64>,
    /// Why it could not be.
    pub record_error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    List(List),
    Project(Box<Update>),
    Work(Work),
}

/// All that is known, for a window that starts listening.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub list: Option<List>,
    pub projects: Vec<Update>,
    pub work: Option<Work>,
}

type AskGithub = Box<dyn Fn(Ask) -> Answer + Send + Sync>;
type KeepUp = Box<dyn Fn(&keep_up::Ask) -> Result<Kept, String> + Send + Sync>;

/// Whom the watcher asks beside git.
struct Sources {
    github: AskGithub,
    landed: KeepUp,
    sessions: Box<dyn Fn() -> Listed + Send + Sync>,
    runner: Box<dyn Fn() -> Status + Send + Sync>,
}

struct Entry {
    git: bool,
    looking: bool,
    asking: bool,
    peek: String,
    print: Option<String>,
    peek_due: Instant,
    look_due: Instant,
    ask_due: Instant,
    /// The next look scans whatever it finds.
    scan: bool,
    look_wanted: Wanted,
    ask_wanted: Wanted,
    /// Refresh was pressed: GitHub is asked for it even in a wait.
    owner: bool,
    /// The owner's Scan met a wait of GitHub: it is asked after that, also in a pause.
    ask_later: bool,
    /// Up to which of `ask_wanted` the question that is on its way to GitHub answers.
    on_its_way: Option<u64>,
    /// `ask_later` is only for the case that the question on its way brings no whole answer.
    unless_answered: bool,
    /// Raised when `origin` becomes another repository: an answer about the one before is dropped.
    origin: u64,
    facts: Option<Arc<GithubFacts>>,
    look: Option<Look>,
    feed: Option<FeedState>,
    /// A session or a runner job is on it.
    worked_on: bool,
    failures: u32,
    /// Answers in a row without the checks.
    missed: u32,
    project: Option<Project>,
    content: u64,
    changed_at: Option<Instant>,
    error: Option<String>,
    read_at: Option<i64>,
    github_at: Option<i64>,
    github_error: Option<String>,
    /// What the record holds, as far as is known, and when it is to be brought up to date.
    recorded: Option<Head>,
    record_due: Option<Instant>,
    record_failures: u32,
    recorded_at: Option<i64>,
    record_error: Option<String>,
}

impl Entry {
    fn new(git: bool, asks: Asks, now: Instant, owner: bool) -> Self {
        let mut e = Entry {
            git,
            looking: false,
            asking: false,
            peek: String::new(),
            print: None,
            peek_due: now,
            look_due: now,
            ask_due: now,
            scan: true,
            look_wanted: Wanted::default(),
            ask_wanted: Wanted::default(),
            owner: false,
            ask_later: false,
            on_its_way: None,
            unless_answered: false,
            origin: 0,
            facts: None,
            look: None,
            feed: None,
            worked_on: false,
            failures: 0,
            missed: 0,
            project: None,
            content: 0,
            changed_at: None,
            error: None,
            read_at: None,
            github_at: None,
            github_error: None,
            recorded: None,
            record_due: None,
            record_failures: 0,
            recorded_at: None,
            record_error: None,
        };
        e.want(asks, now, owner);
        e
    }

    /// `owner`: by a click of the owner, not by itself.
    fn want(&mut self, asks: Asks, now: Instant, owner: bool) {
        self.want_scan(now, owner);
        self.ask_wanted.answered = self.ask_wanted.asked;
        if self.git {
            self.want_github(asks, now, owner);
        }
        self.failures = 0;
        self.missed = 0;
        self.record_failures = 0;
        self.record_due = self.record_due.map(|_| now);
    }

    /// Bring the record up to date when the default branch is not where it was.
    fn want_record(&mut self, now: Instant) {
        let head = self.look.as_ref().and_then(Head::of);
        if head.is_none() || head == self.recorded {
            self.record_due = None;
        } else if self.record_due.is_none() {
            self.record_due = Some(now);
        }
    }

    /// Nothing is known any more of the repository on GitHub.
    fn forget_record(&mut self) {
        self.recorded = None;
        self.record_due = None;
        self.record_failures = 0;
        self.recorded_at = None;
        self.record_error = None;
    }

    fn want_scan(&mut self, now: Instant, owner: bool) {
        self.scan = true;
        self.look_wanted.ask(owner);
        self.look_due = now;
    }

    /// In a wait this comes first when it is over, and nobody waits for it until then.
    fn want_github(&mut self, asks: Asks, now: Instant, owner: bool) {
        if asks == Asks::Off {
            self.ask_later = false;
            return;
        }
        self.ask_due = now;
        if asks == Asks::Now || self.owner {
            self.ask_wanted.ask(owner);
        } else {
            self.ask_later |= owner;
            self.unless_answered &= !owner;
        }
    }

    /// Something was asked for and will come. In a pause that is only what the owner asked for.
    fn waiting(&self, paused: bool) -> bool {
        if paused {
            self.look_wanted.owed() || self.ask_wanted.owed()
        } else {
            self.look_wanted.open() || self.ask_wanted.open()
        }
    }

    fn owner_asks(&self) -> bool {
        self.owner || self.ask_later || self.ask_wanted.owed()
    }

    fn due(&self) -> Instant {
        self.peek_due.min(self.look_due)
    }
}

/// Whether GitHub is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asks {
    /// The switch is off.
    Off,
    /// Not before the wait for all repositories is over.
    Later,
    Now,
}

#[derive(Default)]
struct State {
    generation: u64,
    settings: Option<Settings>,
    found: Option<Vec<Found>>,
    found_error: Option<String>,
    discover_due: Option<Instant>,
    discovering: bool,
    /// The owner asked for the search.
    discover_wanted: bool,
    entries: BTreeMap<String, Entry>,
    screen: Option<String>,
    looks: usize,
    questions: usize,
    /// For all repositories: the limit is the account's.
    github_wait: Option<(Instant, i64)>,
    /// `None` until it was read for this folder.
    work: Option<Work>,
    work_due: Option<Instant>,
    work_wanted: Wanted,
    listening: bool,
    /// One project at a time: it is in no hurry.
    recording: bool,
    /// After a failure no other project is tried at once: they may share the cause.
    record_rest: Option<Instant>,
    paused: bool,
    /// Raised by every pause: what began before it and was not asked for by the owner is given up.
    pauses: u64,
    scans: u64,
    stopped: bool,
}

impl State {
    /// A listing that runs already may have begun too early, so it is followed by another.
    fn want_work(&mut self, now: Instant, owner: bool) {
        self.work_wanted.ask(owner);
        self.work_due = Some(now);
    }

    fn asks(&self) -> Asks {
        match &self.settings {
            Some(s) if s.use_gh && self.github_wait.is_some() => Asks::Later,
            Some(s) if s.use_gh => Asks::Now,
            _ => Asks::Off,
        }
    }
}

struct Shared {
    state: Mutex<State>,
    /// Something ended or was asked for.
    wake: Condvar,
    out: Mutex<Sender<Event>>,
    sources: Sources,
    times: Times,
    data_dir: Option<PathBuf>,
}

/// The running watcher. Dropping it ends its thread; a look under way finishes and is forgotten.
pub struct Watcher(Arc<Shared>);

fn millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn content_of(p: &Project) -> u64 {
    let mut h = DefaultHasher::new();
    serde_json::to_string(p).unwrap_or_default().hash(&mut h);
    h.finish()
}

fn panicked() -> String {
    "the look at this project broke off".into()
}

impl Watcher {
    /// Start with nothing to watch. `sink` is called from one thread, in order.
    pub fn start(
        data_dir: Option<PathBuf>,
        sink: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, String> {
        let data = data_dir.clone();
        let sources = Sources {
            github: Box::new(github_watch::ask),
            landed: Box::new(keep_up::keep_up),
            sessions: Box::new(sessions::list),
            runner: Box::new(move || runner_status(data.as_deref())),
        };
        Self::start_with(data_dir, sink, sources, Times::default())
    }

    fn start_with(
        data_dir: Option<PathBuf>,
        sink: impl Fn(Event) + Send + 'static,
        sources: Sources,
        times: Times,
    ) -> Result<Self, String> {
        let (tx, rx) = channel();
        let named = |n: &str| std::thread::Builder::new().name(n.into());
        named("watch-out")
            .spawn(move || rx.into_iter().for_each(sink))
            .map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            wake: Condvar::new(),
            out: Mutex::new(tx),
            sources,
            times,
            data_dir,
        });
        let run = shared.clone();
        named("watch")
            .spawn(move || run.run())
            .map_err(|e| e.to_string())?;
        Ok(Watcher(shared))
    }

    /// Watch this folder, as the owner asks. With the same settings as now, look at everything again.
    pub fn watch(&self, settings: Settings) {
        self.take(settings, true);
    }

    /// Watch what was saved when the app was last closed. In a pause nothing is read for it.
    pub fn watch_saved(&self, settings: Settings) {
        self.take(settings, false);
    }

    /// Stop everything that is read by itself, or go on with it. What the owner asked for is finished.
    pub fn pause(&self, on: bool) {
        let mut st = self.0.lock();
        if st.paused == on {
            return;
        }
        st.paused = on;
        st.pauses += u64::from(on);
        self.0.send_list(&st);
        // what is not going to be read is not waited for, and is again afterwards
        let changed: Vec<String> = st
            .entries
            .iter()
            .filter(|(_, e)| e.waiting(on) != e.waiting(!on))
            .map(|(path, _)| path.clone())
            .collect();
        for path in changed {
            self.0.send_project(&st, &path, false);
        }
        self.0.wake.notify_all();
    }

    fn take(&self, settings: Settings, owner: bool) {
        let now = Instant::now();
        let mut st = self.0.lock();
        let same = st.settings.as_ref() == Some(&settings);
        let same_root = st
            .settings
            .as_ref()
            .is_some_and(|s| s.root == settings.root);
        if !same {
            st.generation += 1;
            st.discovering = false;
            st.recording = false;
        }
        st.settings = Some(settings);
        let asks = st.asks();
        if same_root {
            // the projects stay on screen while they are read again
            for e in st.entries.values_mut() {
                if !same {
                    // what runs now asked under the other setting, and will be forgotten
                    e.looking = false;
                    e.asking = false;
                    e.facts = None;
                    e.look = None;
                    e.owner = false;
                    e.ask_later = false;
                    e.github_at = None;
                    e.github_error = None;
                    e.forget_record();
                }
                e.want(asks, now, owner);
            }
        } else {
            st.entries.clear();
            st.work = None;
            st.found = None;
            st.found_error = None;
        }
        st.discover_due = Some(now);
        st.discover_wanted = owner;
        if owner {
            st.want_work(now, true);
        } else {
            st.work_due = Some(now);
        }
        self.0.send_list(&st);
        let paths: Vec<String> = st.entries.keys().cloned().collect();
        for path in paths {
            self.0.send_project(&st, &path, false);
        }
        self.0.wake.notify_all();
    }

    /// The project whose page is open. It is looked at at once, and most often while it is.
    pub fn on_screen(&self, path: Option<String>) {
        let mut st = self.0.lock();
        let now = Instant::now();
        if let Some(e) = path.as_ref().and_then(|p| st.entries.get_mut(p)) {
            e.look_due = now;
            self.0.sooner(e, now);
        }
        st.screen = path;
        self.0.wake.notify_all();
    }

    /// Read one project again, GitHub included when it is on, and wait until that is done and sent.
    pub fn refresh(&self, path: &str) -> Result<(), String> {
        let until = Instant::now() + REFRESH;
        let mut st = self.0.lock();
        let generation = st.generation;
        let asks = st.asks();
        let e = st
            .entries
            .get_mut(path)
            .ok_or("this project is not in the watched folder")?;
        e.owner = e.git && asks != Asks::Off;
        e.want(asks, Instant::now(), true);
        self.0.send_project(&st, path, false);
        self.0.wake.notify_all();
        loop {
            if st.generation != generation
                || !st.entries.get(path).is_some_and(|e| e.waiting(st.paused))
            {
                return Ok(());
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("reading this project takes too long".into());
            }
            st = self.0.wait(st, left);
        }
    }

    /// List the sessions and the runner's jobs again, and wait until that is done and sent.
    pub fn refresh_work(&self) -> Result<(), String> {
        let until = Instant::now() + REFRESH_WORK;
        let mut st = self.0.lock();
        st.want_work(Instant::now(), true);
        let mine = st.work_wanted.asked;
        self.0.wake.notify_all();
        while st.work_wanted.answered < mine {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || st.settings.is_none() {
                return Err("listing the sessions takes too long".into());
            }
            st = self.0.wait(st, left);
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = self.0.lock();
        Snapshot {
            list: list_of(&st),
            projects: st
                .entries
                .iter()
                .map(|(path, e)| update_of(&st, path, e, true))
                .collect(),
            work: st.work.clone(),
        }
    }

    /// How many scans were started since the start.
    pub fn scans(&self) -> u64 {
        self.0.lock().scans
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.0.lock().stopped = true;
        self.0.wake.notify_all();
    }
}

fn list_of(st: &State) -> Option<List> {
    st.settings.as_ref().map(|s| List {
        generation: st.generation,
        root: s.root.clone(),
        use_gh: s.use_gh,
        found: st.found.clone(),
        error: st.found_error.clone(),
        github_wait: st.github_wait.filter(|_| s.use_gh).map(|(_, at)| at),
        paused: st.paused,
        searching: !st.paused || st.discover_wanted,
    })
}

fn update_of(st: &State, path: &str, e: &Entry, whole: bool) -> Update {
    Update {
        generation: st.generation,
        path: path.to_string(),
        project: if whole { e.project.clone() } else { None },
        error: e.error.clone(),
        read_at: e.read_at,
        waiting: e.waiting(st.paused),
        github_at: e.github_at,
        github_error: e.github_error.clone(),
        github: e.look.clone(),
        recorded_at: e.recorded_at,
        record_error: e.record_error.clone(),
    }
}

/// What one look found.
enum Looked {
    Same,
    /// Nothing differs; the times of git's files do.
    Print(String),
    Scanned(String, Box<Project>),
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, st: MutexGuard<'a, State>, time: Duration) -> MutexGuard<'a, State> {
        self.wake
            .wait_timeout(st, time)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    // Sent while the state is held, so that events leave in the order things became known.
    fn send(&self, event: Event) {
        let _ = self
            .out
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(event);
    }

    /// In motion now: GitHub is not left to the slower pace that was chosen before.
    fn sooner(&self, e: &mut Entry, now: Instant) {
        if e.failures == 0 {
            e.ask_due = e.ask_due.min(now + self.times.github.motion);
        }
    }

    fn send_list(&self, st: &State) {
        if let Some(list) = list_of(st) {
            self.send(Event::List(list));
        }
    }

    fn send_project(&self, st: &State, path: &str, whole: bool) {
        if let Some(e) = st.entries.get(path) {
            self.send(Event::Project(Box::new(update_of(st, path, e, whole))));
        }
    }

    fn run(self: Arc<Self>) {
        let mut st = self.lock();
        while !st.stopped {
            let next = self.start_due(&mut st);
            let time = next.map_or(Duration::from_secs(60), |at| {
                at.saturating_duration_since(Instant::now())
            });
            // when every slot is taken the next one is overdue: the end of a job wakes this up
            st = self.wait(st, time.max(Duration::from_millis(20)));
        }
    }

    /// Start what is due, the longest overdue first, and say when the next thing is.
    fn start_due(self: &Arc<Self>, st: &mut State) -> Option<Instant> {
        let now = Instant::now();
        let use_gh = st.settings.as_ref()?.use_gh;
        let mut next: Vec<Instant> = Vec::new();
        // by the clock on the wall as well: the other one stands still while the computer sleeps
        if st
            .github_wait
            .is_some_and(|(at, wall)| at <= now || wall <= millis())
        {
            st.github_wait = None;
            self.send_list(st);
        }
        let wait = st.github_wait.map(|(at, _)| at);
        // its end is shown, also when nothing is planned for then
        next.extend(wait);
        let (paused, pauses) = (st.paused, st.pauses);
        if !st.discovering && (!paused || st.discover_wanted) {
            match st.discover_due {
                Some(at) if at <= now => {
                    st.discovering = true;
                    self.job(st.generation, move |s, g| s.discover(g, pauses));
                }
                at => next.extend(at),
            }
        }
        let work = !paused || st.work_wanted.owed();
        if !st.listening && st.found.is_some() && work {
            match st.work_due {
                Some(at) if at <= now => {
                    st.listening = true;
                    self.job(st.generation, move |s, g| s.listen(g, pauses));
                }
                at => next.extend(at),
            }
        }
        // never by the owner's wish, so not in a pause and not in a wait
        if use_gh && !paused && wait.is_none() && !st.recording && self.data_dir.is_some() {
            let first = st
                .entries
                .iter()
                .filter(|(_, e)| e.project.is_some())
                .filter_map(|(path, e)| Some((e.record_due?, path.clone())))
                .min();
            match first {
                Some((at, path)) if at.max(st.record_rest.unwrap_or(at)) <= now => {
                    st.recording = true;
                    self.job(st.generation, move |s, g| s.record(g, pauses, &path));
                }
                first => next.extend(first.map(|(at, _)| at.max(st.record_rest.unwrap_or(at)))),
            }
        }
        let mut due: Vec<(Instant, String, bool)> = Vec::new();
        for (path, e) in &st.entries {
            if !e.looking && (!paused || e.look_wanted.owed()) {
                due.push((e.due(), path.clone(), false));
            }
            if use_gh && e.git && !e.asking && (!paused || e.owner_asks()) {
                // what the owner asks for is asked
                let held = wait.filter(|_| !e.owner);
                due.push((
                    held.map_or(e.ask_due, |w| w.max(e.ask_due)),
                    path.clone(),
                    true,
                ));
            }
        }
        due.sort();
        for (at, path, asks) in due {
            if at > now {
                next.push(at);
                break;
            }
            let (running, most) = if asks {
                (&mut st.questions, QUESTIONS)
            } else {
                (&mut st.looks, LOOKS)
            };
            if *running >= most {
                continue;
            }
            let Some(e) = st.entries.get_mut(&path) else {
                continue;
            };
            *running += 1;
            let generation = st.generation;
            if asks {
                e.asking = true;
                self.job(generation, move |s, g| s.question(g, pauses, &path));
            } else {
                e.looking = true;
                self.job(generation, move |s, g| s.look(g, pauses, &path));
            }
        }
        next.into_iter().min()
    }

    fn job(self: &Arc<Self>, generation: u64, work: impl FnOnce(&Shared, u64) + Send + 'static) {
        let shared = self.clone();
        std::thread::spawn(move || {
            work(&shared, generation);
            shared.wake.notify_all();
        });
    }

    fn discover(&self, generation: u64, pauses: u64) {
        let (root, wanted) = {
            let st = self.lock();
            let Some(s) = st.settings.as_ref() else {
                return;
            };
            (s.root.clone(), st.discover_wanted)
        };
        let answer = catch_unwind(|| discover(&root)).unwrap_or_else(|_| Err(panicked()));
        let mut st = self.lock();
        if st.generation != generation {
            return;
        }
        let now = Instant::now();
        st.discovering = false;
        if st.pauses != pauses && !st.discover_wanted {
            st.discover_due = Some(now);
            return;
        }
        // a Scan during this search is answered by the next one, and what this one finds is found for it too
        let again = st.discover_wanted && !wanted;
        let wanted = st.discover_wanted;
        st.discover_wanted = again;
        st.discover_due = Some(if again {
            now
        } else {
            now + self.times.discover
        });
        let asks = st.asks();
        let before = serde_json::to_string(&list_of(&st)).ok();
        match answer {
            Ok(found) => {
                st.entries
                    .retain(|path, _| found.iter().any(|f| f.path == *path));
                for f in &found {
                    let e = st
                        .entries
                        .entry(f.path.clone())
                        .or_insert_with(|| Entry::new(f.git, asks, now, wanted));
                    if e.git != f.git {
                        e.git = f.git;
                        e.want(asks, now, wanted);
                    }
                }
                let paths = |f: &[Found]| f.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
                if st.found.as_deref().map(paths) != Some(paths(&found)) {
                    st.want_work(now, wanted);
                }
                st.found = Some(found);
                st.found_error = None;
            }
            Err(e) => st.found_error = Some(e),
        }
        if serde_json::to_string(&list_of(&st)).ok() != before {
            self.send_list(&st);
        }
    }

    fn listen(&self, generation: u64, pauses: u64) {
        let (wanted, projects) = {
            let st = self.lock();
            let projects: Vec<String> = st.entries.keys().cloned().collect();
            (st.work_wanted, projects)
        };
        let ask = || {
            let status = (self.sources.runner)();
            let listed = (self.sources.sessions)();
            let places: Vec<_> = projects.iter().flat_map(|p| sessions::places(p)).collect();
            (listed, status, places)
        };
        let (listed, status, places) = catch_unwind(AssertUnwindSafe(ask))
            .unwrap_or_else(|_| (Err(panicked()), Err(panicked()), vec![]));

        let mut st = self.lock();
        st.listening = false;
        let now = Instant::now();
        let given_up = st.pauses != pauses && !wanted.owed();
        if st.generation != generation || given_up {
            // it was about the folder before, or reading was paused
            st.work_due = Some(now);
            return;
        }
        // whoever asked is told also when nothing changed
        let owed = st.work_wanted.answered < wanted.asked;
        st.work_wanted.answered = wanted.asked;
        st.work_due = Some(if st.work_wanted.open() {
            now
        } else {
            now + self.times.work
        });
        let mut work = st.work.clone().unwrap_or_default();
        work = work.next(listed, status, &places, millis());
        work.generation = generation;
        self.set_work(&mut st, work, owed);
    }

    /// Give the jobs to the projects as they are known now, and send what differs.
    fn set_work(&self, st: &mut State, mut work: Work, owed: bool) {
        let now = Instant::now();
        let mut repositories: Vec<(i64, String, String)> = st
            .entries
            .iter()
            .filter_map(|(path, e)| {
                let p = e.project.as_ref()?;
                let repository = github_repo(p.remote.as_deref()?)?;
                Some((p.last_commit_ts, path.clone(), repository))
            })
            .collect();
        // of several clones, the one with the newest commit
        repositories.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
        let repositories: Vec<_> = repositories.into_iter().map(|(_, p, r)| (p, r)).collect();
        work.link(&repositories);
        for (path, e) in &mut st.entries {
            let on = work.on(path);
            if on && !e.worked_on {
                e.look_due = e.look_due.min(now + self.times.local.motion);
                self.sooner(e, now);
            }
            e.worked_on = on;
        }
        if owed || st.work.as_ref().is_none_or(|b| work.differs(b)) {
            self.send(Event::Work(work.clone()));
        }
        st.work = Some(work);
    }

    fn look(&self, generation: u64, pauses: u64, path: &str) {
        let (print, last_peek, facts, use_gh, wanted, scan, full) = {
            let mut st = self.lock();
            let use_gh = st.settings.as_ref().is_some_and(|s| s.use_gh);
            let current = st.generation == generation;
            let kept = st.pauses == pauses;
            let Some(e) = st.entries.get_mut(path).filter(|_| current) else {
                st.looks -= 1;
                return;
            };
            if !kept && !e.look_wanted.owed() {
                e.looking = false;
                st.looks -= 1;
                return;
            }
            let full = e.look_due <= Instant::now();
            (
                e.print.clone(),
                e.peek.clone(),
                e.facts.clone(),
                use_gh,
                e.look_wanted,
                // a look at git's files alone may end without a scan: one that is owed stays owed
                full && std::mem::take(&mut e.scan),
                full,
            )
        };
        let root = Path::new(path);
        // Each look is taken before what it decides about, so that a change in between is seen by the next one.
        let peek = catch_unwind(|| changes::peek(root)).unwrap_or_default();
        let work = || -> Result<Looked, String> {
            if !full && peek == last_peek {
                return Ok(Looked::Same);
            }
            let now = changes::fingerprint(root, self.data_dir.as_deref(), self.times.query_secs)?;
            if !scan && print.as_ref() == Some(&now) {
                return Ok(Looked::Print(now));
            }
            self.lock().scans += 1;
            let github = match &facts {
                _ if !use_gh => Github::Off,
                Some(facts) => Github::Kept(facts),
                None => Github::Unread,
            };
            Ok(Looked::Scanned(now, Box::new(scan_with(path, github)?)))
        };
        let found = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(panicked()));

        let mut st = self.lock();
        st.looks -= 1;
        if st.generation != generation {
            return;
        }
        let screen = st.screen.as_deref() == Some(path);
        let asks = st.asks();
        let kept = st.pauses == pauses;
        let Some(e) = st.entries.get_mut(path) else {
            return;
        };
        let now = Instant::now();
        e.looking = false;
        if !kept && !wanted.owed() {
            e.scan |= scan;
            return;
        }
        e.look_wanted.answered = wanted.asked;
        let had_error = e.error.take();
        let mut whole = false;
        let mut moved = false;
        let full = full || !matches!(found, Ok(Looked::Same));
        match found {
            // not looked at closely: what was wrong still is
            Ok(Looked::Same) => e.error = had_error.clone(),
            Ok(Looked::Print(print)) => e.print = Some(print),
            Ok(Looked::Scanned(print, project)) => {
                e.print = Some(print);
                let content = content_of(&project);
                if e.project.is_none() || content != e.content {
                    // that GitHub answers now, or no longer does, is no change of the project
                    if e.project.as_ref().is_some_and(|p| p.gh == project.gh) {
                        e.changed_at = Some(now);
                    }
                    e.content = content;
                    whole = true;
                }
                let gone = |f: &GithubFacts| project.remote.is_none() && f.repo.is_some();
                if facts
                    .as_ref()
                    .is_some_and(|f| project.gh == UNREAD || gone(f))
                {
                    // `origin` is another repository now, or none
                    e.facts = None;
                    e.look = None;
                    e.feed = None;
                    e.origin += 1;
                    e.want_github(asks, now, wanted.owed());
                    e.github_at = None;
                    e.github_error = None;
                    e.forget_record();
                }
                moved =
                    e.project.as_ref().and_then(|p| p.remote.as_ref()) != project.remote.as_ref();
                e.project = Some(*project);
            }
            Err(why) => {
                e.error = Some(why);
                // what was to be scanned still is
                e.scan |= scan;
            }
        }
        if e.error.is_none() && full {
            e.read_at = Some(millis());
        }
        e.peek = peek;
        e.peek_due = now + self.times.peek;
        if full {
            let every = self.times.local.at(pace_of(e, screen, now));
            // GitHub may have answered during this look
            let owed = e.look_wanted.open() || (e.scan && e.error.is_none());
            e.look_due = if owed {
                now
            } else if e.error.is_some() {
                // it may have taken until the time limit
                now + every.max(self.times.local.quiet)
            } else {
                now + every
            };
        }
        if whole && e.changed_at == Some(now) {
            self.sooner(e, now);
        }
        if whole || wanted.open() || e.error != had_error {
            self.send_project(&st, path, whole);
        }
        if moved {
            if let Some(work) = st.work.clone() {
                self.set_work(&mut st, work, false);
            }
        }
    }

    fn question(&self, generation: u64, pauses: u64, path: &str) {
        let (before, wanted, feed, origin, owned, later) = {
            let mut st = self.lock();
            let current = st.generation == generation;
            let wait = st.github_wait.is_some();
            let kept = st.pauses == pauses;
            let Some(e) = st.entries.get_mut(path).filter(|_| current) else {
                st.questions -= 1;
                return;
            };
            let owned = e.owner_asks();
            if (wait && !e.owner) || (!kept && !owned) {
                // it began while this one was started
                e.asking = false;
                st.questions -= 1;
                return;
            }
            let feed = e.feed.clone();
            let later = std::mem::take(&mut e.ask_later);
            e.unless_answered = false;
            e.on_its_way = Some(e.ask_wanted.asked);
            (e.facts.clone(), e.ask_wanted, feed, e.origin, owned, later)
        };
        let answer = catch_unwind(AssertUnwindSafe(|| {
            (self.sources.github)(Ask {
                root: Path::new(path),
                feed,
                data_dir: self.data_dir.as_deref(),
                now: millis() as u64 / 1000,
                go: &|| {
                    let st = self.lock();
                    let kept = owned || st.pauses == pauses;
                    st.generation == generation && !st.stopped && kept
                },
            })
        }));

        let mut st = self.lock();
        st.questions -= 1;
        if st.generation != generation {
            return;
        }
        let screen = st.screen.as_deref() == Some(path);
        let now = Instant::now();
        let mut waits = false;
        if let Some(until) = answer.as_ref().ok().and_then(|a| a.wait_until) {
            let left = (until as i64 * 1000 - millis()).max(0) as u64;
            let at = now + Duration::from_millis(left);
            if left > 0 && st.github_wait.is_none_or(|(was, _)| was < at) {
                st.github_wait = Some((at, until as i64 * 1000));
                self.send_list(&st);
            }
            waits = left > 0;
            if waits {
                // nobody waits an hour for these
                let mut ended = Vec::new();
                for (other, e) in &mut st.entries {
                    if !e.owner && e.ask_wanted.open() {
                        // what the owner asked for before this question is answered by it, as far as it was
                        let mine = other == path && owned;
                        if e.ask_wanted.owed() && !mine {
                            let coming = e.on_its_way.is_some_and(|n| e.ask_wanted.owner <= n);
                            e.unless_answered = coming && (e.unless_answered || !e.ask_later);
                            e.ask_later = true;
                        }
                        e.ask_wanted.answered = e.ask_wanted.asked;
                        ended.push(other.clone());
                    }
                }
                for other in ended {
                    self.send_project(&st, &other, false);
                }
            }
        }
        let kept = owned || st.pauses == pauses;
        let Some(e) = st.entries.get_mut(path) else {
            return;
        };
        e.asking = false;
        e.on_its_way = None;
        let unless_answered = std::mem::take(&mut e.unless_answered);
        if !kept {
            // broken off: what it says is not whole
            return;
        }
        if e.origin != origin {
            e.ask_due = now;
            e.ask_later |= later;
            return;
        }
        e.ask_wanted.answered = e.ask_wanted.answered.max(wanted.asked);
        e.owner &= e.ask_wanted.open();
        let problem = match answer {
            Ok(Answer {
                facts,
                look,
                feed,
                failed,
                ..
            }) => {
                let problem = facts.problem().map(String::from);
                e.look = look;
                e.feed = feed;
                e.want_record(now);
                e.missed = if failed {
                    e.missed.saturating_add(1)
                } else {
                    0
                };
                let facts = facts.or_before(before.as_deref());
                if !before.as_ref().is_some_and(|b| b.same(&facts)) {
                    e.facts = Some(Arc::new(facts));
                    // shown by a scan, which joins it with what is on this computer
                    e.scan = true;
                    e.look_due = now;
                    if wanted.open() || owned {
                        e.want_scan(now, owned);
                    }
                }
                problem
            }
            Err(_) => {
                e.look = None;
                Some(panicked())
            }
        };
        if unless_answered && problem.is_none() && e.missed == 0 {
            e.ask_later = false;
        }
        // what the owner asked for and GitHub refused comes after its wait
        e.ask_later |= waits && owned && (problem.is_some() || e.missed > 0);
        e.failures = if problem.is_some() {
            e.failures.saturating_add(1)
        } else {
            e.github_at = Some(millis());
            0
        };
        e.github_error = problem;
        let every = self.times.github;
        e.ask_due = if e.ask_wanted.open() {
            now
        } else {
            let pace = every.at(pace_of(e, screen, now));
            // the rest was read, so without the checks alone it does not become as slow
            now + after_failures(pace, e.failures, every.still).max(after_failures(
                pace,
                e.missed,
                every.quiet,
            ))
        };
        self.send_project(&st, path, false);
    }
}

impl Shared {
    fn record(&self, generation: u64, pauses: u64, path: &str) {
        let go = || {
            let st = self.lock();
            let calm = st.pauses == pauses && st.github_wait.is_none();
            st.generation == generation && calm && !st.stopped
        };
        let (project, head, origin) = {
            let mut st = self.lock();
            if st.generation != generation {
                return;
            }
            let e = st.entries.get(path);
            let ready = e.and_then(|e| {
                let head = e.look.as_ref().and_then(Head::of)?;
                Some((e.project.clone()?, head, e.origin))
            });
            let Some(ready) = ready else {
                st.recording = false;
                if let Some(e) = st.entries.get_mut(path) {
                    e.record_due = None;
                }
                return;
            };
            ready
        };
        let answer = catch_unwind(AssertUnwindSafe(|| {
            let Some(data_dir) = self.data_dir.as_deref() else {
                return Ok(Kept::Known);
            };
            (self.sources.landed)(&keep_up::Ask {
                project: &project,
                data_dir,
                head: &head,
                go: &go,
            })
        }))
        .unwrap_or_else(|_| Err(panicked()));

        let mut st = self.lock();
        if st.generation != generation {
            return;
        }
        st.recording = false;
        let kept = st.pauses == pauses;
        let now = Instant::now();
        let Some(e) = st.entries.get_mut(path) else {
            return;
        };
        if e.origin != origin || (!kept && answer.is_err()) || answer == Ok(Kept::Stopped) {
            // still due, for the repository it is now
            return;
        }
        let was = e.record_error.take();
        e.record_due = None;
        match answer {
            Ok(done) => {
                e.recorded = Some(head);
                e.record_failures = 0;
                if done == Kept::Saved {
                    e.recorded_at = Some(millis());
                }
                // the branch may have moved meanwhile
                e.want_record(now);
                if done == Kept::Saved || was.is_some() {
                    self.send_project(&st, path, false);
                }
            }
            Err(why) => {
                e.record_failures = e.record_failures.saturating_add(1);
                let every = self.times.github;
                let wait = after_failures(every.motion, e.record_failures, every.still);
                e.record_due = Some(now + wait);
                e.record_error = Some(why);
                let changed = e.record_error != was;
                st.record_rest = Some(now + every.motion);
                if changed {
                    self.send_project(&st, path, false);
                }
            }
        }
    }
}

fn pace_of(e: &Entry, on_screen: bool, now: Instant) -> pace::Pace {
    pace(&Facts {
        open_pulls: e.project.as_ref().is_some_and(|p| !p.prs.is_empty())
            || e.look.as_ref().is_some_and(Look::settling),
        worked_on: e.worked_on,
        on_screen,
        since_change: e.changed_at.map(|at| now.saturating_duration_since(at)),
        last_commit_ts: e.project.as_ref().map_or(0, |p| p.last_commit_ts),
        now: millis() / 1000,
    })
}

#[cfg(test)]
mod tests;
