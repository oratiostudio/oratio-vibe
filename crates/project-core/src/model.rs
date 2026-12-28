use crate::queue::Queue;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Done,
    Partial,
    Todo,
    Blocked,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Checkbox,
    Table,
    Bullet,
    CodeTodo,
    /// An open or closed GitHub issue. Shown, searched and counted, but never put in a run queue.
    Issue,
    /// The Status line of a spec file, a summary rather than a task.
    Spec,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub text: String,
    pub state: State,
    pub kind: Kind,
    /// Path relative to the project root.
    pub file: String,
    pub line: u32,
    /// Heading path, e.g. "Phase 2 › Sync".
    pub section: String,
    /// Pull request numbers mentioned in the text ("PR 265", "#12").
    pub refs: Vec<u32>,
    /// TODO / FIXME / HACK for code items.
    pub tag: Option<String>,
    /// Change-detection hash of `text`. It does not depend on the id, which shifts between scans.
    #[serde(default)]
    pub hash: String,
    /// A stable id at the start of the row (`Q54`, `HD-131`), kept as the item's reference.
    #[serde(default)]
    pub row_id: Option<String>,
    /// The whole row without its acceptance check, set only when that was shortened, with its `**` and backtick markers kept. For the app's details view
    /// alone: it is left out of every MCP, command-line and export answer (see `share`). At most `parse::MAX_FULL_TEXT`
    /// characters; one more, an ellipsis, says it was cut there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_text: Option<String>,
    /// What the "Depends on" column of its table says, as written (see `depends`). Left out of every answer, as `full_text` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends: Option<String>,
    /// `text` without its acceptance check, set only when it holds one. `text` stays whole: the hash and an approval go by it.
    /// Read it through [`Item::title`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bare: Option<String>,
    /// The acceptance check of the row (see `done_when`). As private as `text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
    /// The row as the file has it, for an approval. As private as `text`, and in no answer.
    #[serde(skip)]
    pub source: Source,
}

/// What an approval of an item covers, as the file has it: Markdown's marks, link targets and all. Each is one line, however long, with
/// its white space collapsed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// Every cell of a table row, or a list row with the lines its text goes on in. Without the mark of a checkbox.
    pub row: String,
    /// The words of `row` without its Status cell, its acceptance check and Markdown's marks. A ";" ends each cell.
    /// Where the row has cells too many, nothing says which is the check, and none is left out.
    pub name: String,
    /// Of a table row: the cells that make up [`Item::text`] do not name the task, and a later one does or may.
    pub task_elsewhere: bool,
    /// Of such a row, where nothing says which cell is the one of its "Depends on" column: those that can be, with a "," between them.
    pub waits: Option<String>,
    /// `name` with the cells of its goal, value and effort, where it leaves some out: an older version named branches by it.
    pub all: Option<String>,
    /// Of a table row where a cell of [`Item::text`] is a goal, a value or an effort: that text as it is without those cells.
    pub unmarked: Option<String>,
    /// Of a list row: it ends inside a `(done when: …`, so what is below it can be more of the check.
    pub unclosed: bool,
    /// The acceptance check, where it stands below the row: all of it, so also what is nested in its line. It can say more than
    /// [`Item::done_when`], which is only that line, and be there without it. One in the row is in `row`, and in `done_when`, but it is
    /// here if it goes on in a further line. One that is longer than [`crate::MAX_CHECK`] may be cut, but not to less than that.
    pub check: Option<String>,
}

impl Item {
    /// What the row says, without its acceptance check: what is shown, passed on and judged.
    pub fn title(&self) -> &str {
        self.bare.as_deref().unwrap_or(&self.text)
    }

    /// The title without its `(goal: …)`, `(value: …)` and `(effort: …)`: what the row was called before one was written, or another one.
    pub fn name(&self) -> String {
        let whole = self.whole();
        let own = crate::planning::without_marks_but(whole, &self.source.row);
        match &self.full_text {
            _ if own == whole => self.title().to_string(),
            // shortened after the marks are gone, as it was before
            Some(_) => crate::parse::clean_with_full(&own).0,
            None => own,
        }
    }

    /// [`Item::text`] as it was before a cell for its goal, value or effort was put into its row.
    pub fn unmarked(&self) -> &str {
        self.source.unmarked.as_deref().unwrap_or(&self.text)
    }

    /// The item as all cells of its row say it, where those of its short text do not name the task: what it waits for, cites or is
    /// blocked by can stand in any of them. Any other item is as it was.
    pub fn by_all_cells(&self) -> Item {
        let mut it = self.clone();
        if self.source.task_elsewhere {
            it.refs = crate::parse::pr_refs(&self.source.name);
            if it.state != State::Done && crate::parse::says_blocked(&self.source.name) {
                it.state = State::Blocked;
            }
            it.bare = Some(self.source.name.clone());
            // it is of the short text, and would be read in place of the name
            it.full_text = None;
            it.depends = it.depends.or_else(|| self.source.waits.clone());
        }
        it
    }

    /// The same, as long as the row is.
    pub fn whole(&self) -> &str {
        self.full_text.as_deref().unwrap_or(self.title())
    }

    /// Whether a run ledger that names its rows by their text means this one, of `all` items of the project. Words that another row of a
    /// tracker has too name none of them.
    pub fn is_named(&self, row: &str, all: &[Item]) -> bool {
        let named = |i: &Item| row == i.text || row == i.title();
        // another goal can be another row that is no longer there
        let goal = crate::planning::goal_in(row);
        let other = goal.is_some() && goal != crate::planning::goal_in(self.whole());
        let was = match other {
            true => row.to_string(),
            false => crate::planning::without_marks(row),
        };
        let before = |i: &Item| {
            named(i)
                || row == i.unmarked()
                || was == i.name()
                || was == crate::planning::without_marks(i.unmarked())
        };
        let only = |is: &dyn Fn(&Item) -> bool| {
            let other = |i: &Item| i.id != self.id && crate::depends::queueable(i) && is(i);
            is(self) && !all.iter().any(other)
        };
        // or it was named before a goal, a value or an effort was written into it
        only(&named) || !named(self) && only(&before)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub is_default: bool,
    pub current: bool,
    pub ahead: u32,
    pub behind: u32,
    pub last_commit_ts: i64,
    pub last_subject: String,
    /// default | merged | active | idle | stale
    pub status: String,
    pub pr: Option<u32>,
    pub worktree: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pr {
    pub number: u32,
    pub title: String,
    pub branch: String,
    /// From another repository: a branch of the same name here is not its branch.
    #[serde(default)]
    pub fork: bool,
    pub is_draft: bool,
    pub url: String,
    pub updated_at: String,
    pub author: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub done: u32,
    pub partial: u32,
    pub todo: u32,
    pub blocked: u32,
}

impl Counts {
    pub fn total(&self) -> u32 {
        self.done + self.partial + self.todo + self.blocked
    }
    /// Percent complete, counting partly done items as half.
    pub fn percent(&self) -> u32 {
        let t = self.total();
        if t == 0 {
            return 0;
        }
        (((self.done as f64) + (self.partial as f64) * 0.5) / t as f64 * 100.0).round() as u32
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub path: String,
    pub name: String,
    pub git: bool,
    pub github_dir: bool,
    pub agentic: bool,
    /// Why the project looks agentic ("CLAUDE.md", "3 agent co-authored commits"...).
    pub signals: Vec<String>,
    pub branch: Option<String>,
    /// The checked-out commit, so a page can tell that the repository moved.
    #[serde(default)]
    pub head: Option<String>,
    pub default_branch: Option<String>,
    /// How the folder differs from the default branch, where that can make its items out of date (see `folder`).
    #[serde(default)]
    pub folder: Option<crate::folder::Folder>,
    pub dirty: u32,
    pub remote: Option<String>,
    pub last_commit_ts: i64,
    pub worktrees: u32,
    pub items: Vec<Item>,
    pub counts: Counts,
    pub percent: u32,
    pub code_todos: Vec<Item>,
    pub code_todo_total: u32,
    /// Tracker files that were read, relative paths.
    pub sources: Vec<String>,
    pub branches: Vec<Branch>,
    pub prs: Vec<Pr>,
    /// `queue/` branch names the lead runner works on: its job worktrees, and those pushed to the remote. Claims only.
    #[serde(default)]
    pub runner_branches: Vec<String>,
    /// ok | off | unread (on, but not asked yet) | no-remote | no-gh | error: ...
    pub gh: String,
    /// The work queue built from the items above (see `queue`).
    #[serde(default)]
    pub queue: Queue,
    /// A lead / operating prompt file found in the project (relative path), if any.
    #[serde(default)]
    pub lead_prompt: Option<String>,
    /// Run-ledger files found in the project (relative paths).
    #[serde(default)]
    pub ledgers: Vec<String>,
    /// Changes when one of those files does, so that a page showing a run log knows to read it again.
    #[serde(default)]
    pub ledger_stamp: String,
    /// Per-worktree detail from `worktree-core`. Empty until a project is opened (see `worktrees`).
    #[serde(default)]
    pub worktree_detail: Vec<WorktreeInfo>,
    /// `.agentic/project.toml`: absent, valid or invalid (see `manifest`).
    #[serde(default)]
    pub manifest: crate::manifest::ManifestState,
    /// Rows from trackers of kind owner, decisions, in-flight or procedure. They are not in `items`, so they
    /// never count toward progress or the queue.
    #[serde(default)]
    pub tracked: Vec<TrackedItem>,
    /// Decisions and risks as the project wrote them down, closed ones included. Never counted as work.
    #[serde(default)]
    pub log: Vec<crate::decisions::LogEntry>,
    /// What the work is for, and which items say so. Empty without a goals file.
    #[serde(default)]
    pub goals: crate::goals::Goals,
    /// When the line of each row that can wait for the owner was last changed, in seconds, by `file:line` (see `ages`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub changed: std::collections::BTreeMap<String, i64>,
    /// Owner, due date, milestone, goal, value and effort of the items whose rows say any, by `Item::id` (see `planning`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub planned: std::collections::BTreeMap<String, crate::planning::Planned>,
    /// The line of the cut line for the first release, by tracker file (see `planning`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub cuts: std::collections::BTreeMap<String, u32>,
    /// What it should have before new work starts, as far as its files say (see `readiness`). Empty when it is not checked out.
    #[serde(default)]
    pub readiness: Vec<crate::readiness::Need>,
    /// No roadmap tracker was found, so progress is unknown rather than 0%.
    #[serde(default)]
    pub no_tracker: bool,
    /// Read through `gh` for a repository that is not checked out (see `remote`): items and links only. `path` is
    /// `remote:owner/name`, not a folder.
    #[serde(default)]
    pub remote_only: bool,
    /// From `gh` metadata, for a remote-only project. Unknown counts as private.
    #[serde(default)]
    pub remote_visibility: crate::manifest::Visibility,
    /// What GitHub said about a checked-out repository, when GitHub lookups are on; `Unknown` when it was not asked or
    /// could not confirm. `links::visibility_of` combines it with the manifest.
    #[serde(default)]
    pub github_visibility: crate::manifest::Visibility,
    /// The owner turned on "share private items" for this repository (spec 8.3). Set from the app's data folder at the moment an
    /// MCP or command-line answer is built, never read from the UI or a file in the repository, so it is not serialised and a
    /// project that comes from anywhere else is off.
    #[serde(skip)]
    pub share_private_items: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrackedItem {
    pub kind: crate::manifest::TrackerKind,
    pub item: Item,
}

/// One worktree as Oratio Vibe shows it. Mapped from `worktree_core::git::Worktree` so core types never reach the frontend.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub is_main: bool,
    /// SAFE | NEEDS COMMIT | NEEDS PUSH | NEEDS MERGE | ABANDONED | CONFLICTED, from worktree-core
    pub status: String,
    pub reasons: Vec<String>,
    /// agent | assisted | human | unknown
    pub owner: String,
    /// staged + modified + untracked + conflicted
    pub dirty: u32,
    pub ahead: u32,
    pub behind: u32,
    pub last_commit_ts: i64,
    /// The folder is gone but git still lists the worktree.
    pub missing: bool,
    pub ignored_files: Vec<String>,
    /// Programs with this worktree as their working directory, when process checks ran.
    pub live: Option<Vec<String>>,
    /// Links back to intent, filled from the scan.
    pub pr: Option<u32>,
    pub pr_state: Option<String>,
    pub items: Vec<String>,
    pub ledger_row: Option<String>,
    /// worktree-core's evidence verdict and reasons, for display only. `None` until the evidence is read (see `worktrees::attach_evidence`).
    /// Nothing in the cleanup rules reads this field: evidence is advice and never widens what cleanup offers.
    #[serde(default)]
    pub evidence: Option<EvidenceInfo>,
}

/// worktree-core's answer to "is the work in this worktree already on the default branch?", as shown to the owner.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceInfo {
    /// superseded | superseded-but-dirty | partly-on-default | unique-work | unknown
    pub verdict: String,
    /// Why, in worktree-core's words (for example "content-identical: every one of the 3 file(s) the branch changed is identical in origin/main").
    pub reasons: Vec<String>,
}

/// One non-main worktree's evidence, for the org view's In flight band (which has no worktree list of its own).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeEvidenceRow {
    pub path: String,
    pub branch: Option<String>,
    pub evidence: EvidenceInfo,
}
