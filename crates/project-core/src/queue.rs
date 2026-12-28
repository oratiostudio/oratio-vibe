//! The work queue: which unfinished items are ready to be handed to a coding session, in what
//! order, and which are on hold and why. Read-only: it only looks at what the scan already found.

use crate::depends::{in_other_projects, is_called, queueable, Named};
use crate::model::{Branch, Item, Project, State, WorktreeInfo};
use crate::parse::{any, block_words, has, norm, pr_refs};
use crate::planning::without_marks;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    /// Item id from the scan (`i12`).
    pub id: String,
    /// Change-detection hash of the item text, so a row edited after approval can be noticed.
    pub hash: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OnHold {
    pub id: String,
    pub reason: String,
    /// A claim by an agent-named branch that looks abandoned (see `stale_reason`). Still held by default; the owner may take the item back.
    #[serde(default)]
    pub stale: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub ready: Vec<QueueEntry>,
    pub on_hold: Vec<OnHold>,
    /// For each unfinished item that waits for others: their ids, in the order it names them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub waits: BTreeMap<String, Vec<String>>,
}

/// Phrases that mark work a person or an outside account has to do. Matched on whole words, and the
/// matching phrase is shown as the reason, so a false positive is visible and explained.
pub const NEEDS_PERSON: &[&str] = &[
    "certificate",
    "certificates",
    "signing key",
    "signing keys",
    "code signing",
    "notarisation",
    "notarization",
    "legal",
    "manual test",
    "manual check",
    "device test",
    "interview",
    "interviews",
    "stranger test",
    "account setup",
    "account set up",
    "owner work",
    "human required",
    "lawyer",
];

/// FNV-1a 64-bit over the item text. This is change detection for a tracker row, not a security hash.
pub fn item_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.trim().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn open_question() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bopen question\b|\bOQ[- ]?\d+\b").unwrap())
}

const AGENT_PREFIXES: &[&str] = &["claude/", "codex/", "copilot/", "cursor/", "agent/"];

fn words(s: &str) -> Vec<String> {
    norm(s)
        .split_whitespace()
        .filter(|w| w.len() >= 3)
        .map(|w| w.to_string())
        .collect()
}

struct Claim {
    reason: String,
    /// The agent-named branch that holds the claim; `None` for a pull request claim.
    branch: Option<String>,
}

/// An item is claimed when an open or draft pull request cites it, or an agent-named branch carries
/// at least two of the item's significant words in its name.
fn claim_by(p: &Project, it: &Item) -> Option<Claim> {
    if let Some(n) = it
        .refs
        .iter()
        .find(|r| p.prs.iter().any(|x| x.number == **r))
    {
        let draft = p
            .prs
            .iter()
            .find(|x| x.number == *n)
            .map(|x| x.is_draft)
            .unwrap_or(false);
        return Some(Claim {
            reason: format!(
                "claimed by {}pull request #{n}",
                if draft { "draft " } else { "open " }
            ),
            branch: None,
        });
    }
    for b in p
        .branches
        .iter()
        .filter(|b| !b.is_default && b.status != "merged")
    {
        if branch_names_item(&b.name, it) {
            return Some(Claim {
                reason: format!("claimed by branch {}", b.name),
                branch: Some(b.name.clone()),
            });
        }
    }
    // The runner's branches are not in this checkout, so their age is unknown and they never read as stale.
    p.runner_branches
        .iter()
        .find(|b| branch_names_item(b, it))
        .map(|b| Claim {
            reason: format!("claimed by branch {b}"),
            branch: None,
        })
}

/// A branch claim goes stale after this many days without a commit.
pub const STALE_CLAIM_DAYS: i64 = 14;

/// Why an agent-named branch's claim looks abandoned, or `None` when it does not. The worktree, when there is one, must be ABANDONED
/// (clean and idle, or its folder missing), or the branch must have had no commit for 14 days. Either way a program running in the
/// worktree keeps the claim alive, and an unchecked worktree (`live` is `None`) is never read as "nobody there" for the age rule.
pub fn stale_reason(branch: &Branch, wt: Option<&WorktreeInfo>, now: i64) -> Option<String> {
    let busy = wt
        .and_then(|w| w.live.as_ref())
        .is_some_and(|l| !l.is_empty());
    if busy {
        return None;
    }
    if let Some(w) = wt {
        if w.status == "ABANDONED" {
            return Some(if w.missing {
                "its worktree folder is missing".into()
            } else {
                "its worktree is abandoned".into()
            });
        }
        w.live.as_ref()?;
    }
    let days = (now - branch.last_commit_ts) / 86_400;
    if branch.last_commit_ts > 0 && days >= STALE_CLAIM_DAYS {
        return Some(format!("no commit for {days} days and nothing running"));
    }
    None
}

/// The lead runner's job branches. Their names end in the job and attempt (`-j3a1`), which is not part of the item.
const RUNNER_PREFIX: &str = "queue/";

fn without_job_tag(rest: &str) -> &str {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match rest.rsplit_once('-') {
        Some((words, tag))
            if tag
                .strip_prefix('j')
                .and_then(|t| t.split_once('a'))
                .is_some_and(|(j, a)| digits(j) && digits(a)) =>
        {
            words
        }
        _ => rest,
    }
}

const MAX_JOB_WORDS: usize = 6;
const MAX_JOB_SLUG: usize = 48;

/// The words of the runner's branch for an item: plain words only, never its text as it stands, and at least two. The runner
/// names its branches with this and [`branch_names_item`] reads them back with it.
pub fn job_slug(item_text: &str) -> Option<String> {
    let lower = item_text.to_lowercase();
    let mut out = String::new();
    let mut words = 0;
    for w in lower.split(|c: char| !c.is_alphanumeric()) {
        if words == MAX_JOB_WORDS {
            break;
        }
        if w.len() < 3
            || !w.bytes().all(|b| b.is_ascii_alphanumeric())
            || out.len() + w.len() + 1 > MAX_JOB_SLUG
        {
            continue;
        }
        if words > 0 {
            out.push('-');
        }
        out.push_str(w);
        words += 1;
    }
    (words >= 2).then_some(out)
}

/// The text of an item that the runner's branch for it takes its words from: the short one, without the cells of its goal, value and effort, or
/// where a table row's first cells have too few words, all its cells.
pub fn branch_text(it: &Item) -> &str {
    let text = it.unmarked();
    match job_slug(&without_marks(text)) {
        Some(_) => text,
        None => &it.source.name,
    }
}

/// The words of the runner's branch for an item with this [`branch_text`]. Without plain words in it they are a hash of it. What it says of
/// its goal, value and effort is left out: it can change while the branch is there.
pub fn branch_words(text: &str) -> String {
    let own = without_marks(text);
    words_with_marks(if own.is_empty() { text } else { &own })
}

fn words_with_marks(text: &str) -> String {
    job_slug(text).unwrap_or_else(|| format!("item-{}", item_hash(text)))
}

/// An agent-named branch (`claude/…`, `codex/…`) whose name carries at least two significant words of the item and nothing else,
/// or the runner's `queue/` branch for exactly this item (see [`branch_words`]).
pub fn branch_names_item(branch: &str, it: &Item) -> bool {
    if let Some(rest) = branch.strip_prefix(RUNNER_PREFIX) {
        let words = without_job_tag(rest);
        // a goal, a value or an effort can have been written into the row after the branch was made, and an older version took their words too
        // the title leaves out a check, which can be what tells two rows apart. An item that comes back from the window has no `source`
        let title = match &it.done_when {
            Some(check) if it.kind == crate::model::Kind::Table => {
                &format!("{} {check}", it.title())
            }
            // the text of a list row has the check with its "done when"
            Some(_) => "",
            None => it.title(),
        };
        let older = it
            .source
            .all
            .as_deref()
            .filter(|_| job_slug(&it.text).is_none());
        let all = [
            branch_text(it),
            it.unmarked(),
            &it.text,
            title,
            older.unwrap_or_default(),
        ];
        let mut texts = all.into_iter();
        return texts
            .any(|t| !t.is_empty() && (branch_words(t) == words || words_with_marks(t) == words));
    }
    let Some(rest) = AGENT_PREFIXES
        .iter()
        .find_map(|pre| branch.strip_prefix(pre))
    else {
        return false;
    };
    let title = it.name();
    let (bw, item_words) = (words(rest), words(&title));
    // the words of its goal, value and effort can stand beside those of the item, but are none alone
    let cells = it
        .source
        .unmarked
        .as_ref()
        .map(|_| crate::done_when::split(&it.text).0);
    let marked = words(&format!("{} {}", it.title(), cells.unwrap_or_default()));
    let of_item = bw.iter().filter(|w| item_words.contains(w)).count();
    if bw.len() < 2
        || of_item < item_words.len().clamp(1, 2)
        || !bw
            .iter()
            .all(|w| item_words.contains(w) || marked.contains(w))
    {
        return false;
    }
    // a branch for what this row waits for is not work on this row
    let (own, named) = crate::depends::own_and_named(&crate::planning::with_stops(it.title()));
    let (own, named) = (words(&own), words(&named));
    bw.iter().all(|w| own.contains(w)) || !bw.iter().all(|w| named.contains(w))
}

/// The first unfinished item that `it` waits for (see [`Named`]). The queue orders a dependency first; a runner has to wait until
/// it is done.
pub fn unfinished_dependency<'a>(items: &'a [Item], it: &Item) -> Option<&'a Item> {
    Named::new(items).waits_for(it).first().copied()
}

/// Whether these words alone would keep a new row out of the queue, or tie it to a pull request.
pub(crate) fn stops(text: &str) -> bool {
    let n = norm(text);
    block_words(&n)
        || open_question().is_match(text)
        || !pr_refs(text).is_empty()
        || NEEDS_PERSON.iter().any(|ph| has(&n, norm(ph).trim()))
}

/// Build the queue with the default rules.
pub fn build_queue(p: &Project) -> Queue {
    build_queue_with(p, NEEDS_PERSON)
}

pub fn build_queue_with(p: &Project, person_phrases: &[&str]) -> Queue {
    build_queue_full(p, person_phrases, &[], None)
}

/// The queue with stale branch claims marked. `wts` and `now` come from an opened project's worktree snapshot; a stale claim stays
/// on hold (never ticked by default) but is flagged so the owner can take the item back.
pub fn build_queue_with_worktrees(p: &Project, wts: &[WorktreeInfo], now: i64) -> Queue {
    build_queue_full(p, NEEDS_PERSON, wts, Some(now))
}

fn build_queue_full(
    p: &Project,
    person_phrases: &[&str],
    wts: &[WorktreeInfo],
    now: Option<i64>,
) -> Queue {
    let mut stale: Vec<bool> = Vec::new();
    let cand: Vec<&Item> = p
        .items
        .iter()
        .filter(|i| {
            queueable(i) && matches!(i.state, State::Todo | State::Partial | State::Blocked)
        })
        .collect();

    // 1. rules that look at one item
    let mut hold: Vec<Option<String>> = cand
        .iter()
        .map(|it| {
            if it.state == State::Blocked {
                return Some("marked blocked".to_string());
            }
            if open_question().is_match(it.title()) {
                return Some("cites an open question".to_string());
            }
            let n = norm(it.title());
            if let Some(ph) = person_phrases.iter().find(|ph| has(&n, norm(ph).trim())) {
                return Some(format!("needs a person or an account ({ph})"));
            }
            let c = claim_by(p, it)?;
            let why = match (&c.branch, now) {
                (Some(b), Some(now)) => p.branches.iter().find(|x| &x.name == b).and_then(|br| {
                    stale_reason(
                        br,
                        wts.iter().find(|w| w.branch.as_deref() == Some(b.as_str())),
                        now,
                    )
                }),
                _ => None,
            };
            Some(match why {
                Some(w) => format!(
                    "stale claim: {} but {w}. Tick it in the queue to take it back",
                    c.reason
                ),
                None => c.reason,
            })
        })
        .collect();
    stale.extend(
        hold.iter()
            .map(|h| h.as_ref().is_some_and(|r| r.starts_with("stale claim: "))),
    );

    // 2. dependencies: every unfinished item a row names
    let named = Named::new(&p.items);
    let deps: Vec<Vec<usize>> = cand
        .iter()
        .map(|it| {
            let on = named.waits_for(it);
            on.iter()
                .filter_map(|o| cand.iter().position(|c| c.id == o.id))
                .collect()
        })
        .collect();
    loop {
        let mut changed = false;
        for ix in 0..cand.len() {
            if hold[ix].is_none() {
                if let Some(t) = deps[ix].iter().find(|t| hold[**t].is_some()) {
                    let why = format!("depends on a held item: {}", short(cand[*t].title()));
                    hold[ix] = Some(why);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    // 3. order: file order, dependencies first (stable)
    let ready_ix: Vec<usize> = (0..cand.len()).filter(|i| hold[*i].is_none()).collect();
    let mut placed: Vec<usize> = Vec::new();
    let mut rest = ready_ix.clone();
    while !rest.is_empty() {
        let pick = rest.iter().position(|ix| {
            let mut on = deps[*ix].iter();
            on.all(|t| placed.contains(t) || !ready_ix.contains(t))
        });
        let at = pick.unwrap_or(0); // a dependency cycle: keep file order
        placed.push(rest.remove(at));
    }

    Queue {
        ready: placed
            .iter()
            .map(|ix| QueueEntry {
                id: cand[*ix].id.clone(),
                hash: item_hash(&cand[*ix].text),
            })
            .collect(),
        on_hold: (0..cand.len())
            .filter_map(|i| {
                hold[i].clone().map(|r| OnHold {
                    id: cand[i].id.clone(),
                    stale: stale[i],
                    reason: r,
                })
            })
            .collect(),
        waits: (0..cand.len())
            .filter(|i| !deps[*i].is_empty())
            .map(|i| {
                let on = deps[i].iter().map(|t| cand[*t].id.clone()).collect();
                (cand[i].id.clone(), on)
            })
            .collect(),
    }
}

/// Cross-project dependencies: `depends on <project>: <item text>` names an unfinished item in another project of the same
/// programme. The item is on hold while that item is not done. Anything that does not name a known project, or finds no
/// matching item, is left alone (it may be a plain same-project dependency, handled by the queue itself).
/// Returns holds for items of `p` that are still unfinished; the caller moves them out of `ready`.
pub fn cross_project_holds(p: &Project, others: &[Project]) -> Vec<OnHold> {
    let mut out = Vec::new();
    for it in p
        .items
        .iter()
        .filter(|i| queueable(i) && matches!(i.state, State::Todo | State::Partial))
    {
        // two projects can have one name: held while any matching item of any of them is unfinished; a target that is only
        // found as done does not hold
        let waits = in_other_projects(it).into_iter().find_map(|(proj, text)| {
            if proj.len() < 2 || text.len() < 3 {
                return None;
            }
            let named = others
                .iter()
                .filter(|o| o.path != p.path && norm(&o.name).trim() == proj);
            named
                .flat_map(|o| o.items.iter().map(move |i| (o, i)))
                .find(|(_, i)| queueable(i) && i.state != State::Done && is_called(i, &text))
        });
        if let Some((other, t)) = waits {
            out.push(OnHold {
                id: it.id.clone(),
                stale: false,
                reason: format!("depends on {}: {}", other.name, short(t.title())),
            });
        }
    }
    out
}

fn short(s: &str) -> String {
    if s.chars().count() > 60 {
        format!("{}…", s.chars().take(59).collect::<String>())
    } else {
        s.to_string()
    }
}

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "archive",
    "archived",
    "venv",
    "__pycache__",
    "Pods",
];

/// The approved rows that are no longer unfinished rows with the same text, title and acceptance check under the same heading of the same file. Their line
/// may differ, except where several rows are equal: then only the line says which one was approved.
pub fn changed_rows<'a>(
    now: &[Item],
    approved: &'a [crate::handoff::ApprovedItem],
) -> Vec<&'a crate::handoff::ApprovedItem> {
    // the title can hold words that are not in the text: those after a long check, or of a cell further on
    type Row<'a> = (
        &'a str,
        &'a str,
        &'a str,
        (&'a str, &'a str),
        Option<&'a str>,
    );
    let mut rows: HashMap<Row, Vec<&Item>> = HashMap::new();
    for i in now {
        let check = i.done_when.as_deref();
        rows.entry((&i.file, &i.section, &i.hash, (&i.text, i.title()), check))
            .or_default()
            .push(i);
    }
    let row = |a: &'a crate::handoff::ApprovedItem| -> Row<'a> {
        let check = a.done_when.as_deref();
        (&a.file, &a.section, &a.hash, (&a.text, a.title()), check)
    };
    let mut times: HashMap<Row, usize> = HashMap::new();
    for a in approved {
        *times.entry(row(a)).or_default() += 1;
    }
    let unfinished = |i: &Item| matches!(i.state, State::Todo | State::Partial);
    approved
        .iter()
        .filter(|a| {
            let key = row(a);
            match rows.get(&key).map(Vec::as_slice) {
                Some([only]) => !(unfinished(only) && times[&key] == 1),
                Some(equal) => !equal.iter().any(|i| i.line == a.line && unfinished(i)),
                None => true,
            }
        })
        .collect()
}

/// Find a lead / operating prompt file (for example `prompts/dev-lead.md`), nearest to the root first.
/// A run log is never one: the starter prompt has agents keep `build-log/DEVLEAD_RUN.md`, whose name would match.
pub fn find_lead_prompt(root: &Path) -> Option<String> {
    let mut found: Vec<(usize, String)> = Vec::new();
    walk(root, root, 0, &mut |rel, depth| {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let run_log = crate::ledger::DEFAULT_PATTERNS
            .iter()
            .any(|p| crate::ledger::glob_match(p, name));
        if run_log || !name.to_lowercase().ends_with(".md") {
            return;
        }
        let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(name);
        let n = norm(stem);
        if any(
            &n,
            &[
                "dev lead",
                "devlead",
                "development lead",
                "lead manager",
                "operating prompt",
            ],
        ) {
            found.push((depth, rel.to_string()));
        }
    });
    found.sort();
    found.into_iter().next().map(|x| x.1)
}

pub(crate) fn walk(root: &Path, dir: &Path, depth: usize, f: &mut dyn FnMut(&str, usize)) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            if depth < 3 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                walk(root, &e.path(), depth + 1, f);
            }
        } else if let Ok(rel) = e.path().strip_prefix(root) {
            f(&rel.to_string_lossy().replace('\\', "/"), depth);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Kind;
    use crate::model::{Branch, Counts, Pr};

    fn item(n: usize, text: &str, state: State, refs: Vec<u32>) -> Item {
        Item {
            id: format!("i{n}"),
            text: text.into(),
            state,
            kind: Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: n as u32 + 1,
            section: String::new(),
            refs,
            tag: None,
            hash: item_hash(text),
            row_id: None,
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        }
    }

    pub(crate) fn project(items: Vec<Item>) -> Project {
        Project {
            head: None,
            path: "/p".into(),
            name: "p".into(),
            git: true,
            github_dir: false,
            agentic: false,
            signals: vec![],
            branch: None,
            default_branch: None,
            folder: None,
            dirty: 0,
            remote: None,
            last_commit_ts: 0,
            worktrees: 0,
            worktree_detail: vec![],
            items,
            counts: Counts::default(),
            percent: 0,
            code_todos: vec![],
            code_todo_total: 0,
            sources: vec![],
            branches: vec![],
            prs: vec![],
            runner_branches: vec![],
            gh: "off".into(),
            queue: Queue::default(),
            lead_prompt: None,
            ledgers: vec![],
            ledger_stamp: String::new(),
            manifest: Default::default(),
            tracked: vec![],
            log: vec![],
            goals: Default::default(),
            planned: Default::default(),
            cuts: Default::default(),
            changed: Default::default(),
            readiness: vec![],
            no_tracker: false,
            remote_only: false,
            remote_visibility: Default::default(),
            github_visibility: Default::default(),
            share_private_items: false,
        }
    }

    fn pr(n: u32, draft: bool) -> Pr {
        Pr {
            number: n,
            title: "t".into(),
            branch: "b".into(),
            fork: false,
            is_draft: draft,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }
    }

    fn branch(name: &str) -> Branch {
        Branch {
            name: name.into(),
            is_default: false,
            current: false,
            ahead: 1,
            behind: 0,
            last_commit_ts: 0,
            last_subject: String::new(),
            status: "active".into(),
            pr: None,
            worktree: None,
        }
    }

    #[test]
    fn a_branch_only_the_runner_has_holds_its_item() {
        let mut p = project(vec![item(0, "Add the export screen", State::Todo, vec![])]);
        p.runner_branches = vec!["queue/add-the-export-screen-j1a1".into()];
        assert_eq!(
            why(&build_queue(&p), "i0"),
            "claimed by branch queue/add-the-export-screen-j1a1"
        );
    }

    #[test]
    fn a_runner_job_branch_claims_its_item() {
        let it = item(1, "Add the export screen", State::Todo, vec![]);
        assert!(branch_names_item("queue/add-the-export-screen-j12a1", &it));
        assert!(branch_names_item("queue/add-the-export-screen", &it));
        assert!(
            !branch_names_item("queue/export-screen", &it),
            "some of the words may be another item's branch"
        );
        assert!(
            !branch_names_item("queue/add-the-export-screen-j100", &it),
            "not a job and attempt tag"
        );
        assert!(
            !branch_names_item("claude/add-the-export-screen-j1a1", &it),
            "the tag is the runner's alone"
        );
        assert!(!branch_names_item("feature/add-the-export-screen", &it));
        let waits = item(
            1,
            "Slice it thin, depends on Bake bread",
            State::Todo,
            vec![],
        );
        assert!(!branch_names_item("claude/bake-bread", &waits));
        assert!(branch_names_item("claude/slice-thin", &waits));
        let title = item(1, "Remove what depends on Flow", State::Todo, vec![]);
        assert!(branch_names_item("claude/remove-flow", &title));
    }

    #[test]
    fn a_runner_claim_holds_only_its_own_item() {
        let mut p = project(vec![
            item(0, "Add the export screen", State::Todo, vec![]),
            item(1, "Add the export screen for admins", State::Todo, vec![]),
            item(2, "Export screen", State::Todo, vec![]),
        ]);
        p.runner_branches = vec!["queue/add-the-export-screen-j1a1".into()];
        assert_eq!(ids(&build_queue(&p)), vec!["i1", "i2"]);
        p.runner_branches = vec!["queue/add-the-export-screen-for-admins-j2a1".into()];
        assert_eq!(ids(&build_queue(&p)), vec!["i0", "i2"]);
    }

    fn ids(q: &Queue) -> Vec<&str> {
        q.ready.iter().map(|e| e.id.as_str()).collect()
    }

    fn why<'a>(q: &'a Queue, id: &str) -> &'a str {
        &q.on_hold.iter().find(|h| h.id == id).unwrap().reason
    }

    #[test]
    fn done_items_and_code_todos_are_not_queued() {
        let mut ct = item(2, "wire this up", State::Todo, vec![]);
        ct.kind = Kind::CodeTodo;
        let q = build_queue(&project(vec![
            item(0, "shipped", State::Done, vec![]),
            item(1, "add export", State::Todo, vec![]),
            ct,
        ]));
        assert_eq!(ids(&q), vec!["i1"]);
        assert!(q.on_hold.is_empty());
    }

    #[test]
    fn blocked_questions_and_people_are_on_hold_with_a_reason() {
        let q = build_queue(&project(vec![
            item(0, "waiting on keys", State::Blocked, vec![]),
            item(1, "pick pricing (see OQ-12)", State::Todo, vec![]),
            item(2, "Buy a code signing certificate", State::Todo, vec![]),
            item(3, "Run the manual test on a device", State::Todo, vec![]),
            item(4, "Add dark mode", State::Todo, vec![]),
        ]));
        assert_eq!(ids(&q), vec!["i4"]);
        assert_eq!(why(&q, "i0"), "marked blocked");
        assert_eq!(why(&q, "i1"), "cites an open question");
        assert!(
            why(&q, "i2").starts_with("needs a person or an account (certificate"),
            "{}",
            why(&q, "i2")
        );
        assert!(why(&q, "i3").contains("manual test"));
    }

    #[test]
    fn words_only_match_whole_words() {
        let q = build_queue(&project(vec![
            item(0, "Add illegal-state checks", State::Todo, vec![]),
            item(1, "Update the legal page", State::Todo, vec![]),
        ]));
        assert_eq!(ids(&q), vec!["i0"]);
        assert!(why(&q, "i1").contains("legal"));
    }

    #[test]
    fn claimed_by_a_pull_request_or_an_agent_branch() {
        let mut p = project(vec![
            item(0, "Sync engine", State::Partial, vec![12]),
            item(1, "Export to CSV", State::Todo, vec![13]),
            item(2, "Add export to PDF", State::Todo, vec![]),
            item(3, "Billing page", State::Todo, vec![99]),
        ]);
        p.prs = vec![pr(12, false), pr(13, true)];
        p.branches = vec![branch("claude/export-pdf"), branch("feature/billing-page")];
        let q = build_queue(&p);
        assert_eq!(why(&q, "i0"), "claimed by open pull request #12");
        assert_eq!(why(&q, "i1"), "claimed by draft pull request #13");
        assert_eq!(why(&q, "i2"), "claimed by branch claude/export-pdf");
        // a branch without an agent prefix, and a PR that is not open, claim nothing
        assert_eq!(ids(&q), vec!["i3"]);
    }

    #[test]
    fn partial_work_nobody_claimed_is_ready() {
        let q = build_queue(&project(vec![item(
            0,
            "Half-built importer",
            State::Partial,
            vec![],
        )]));
        assert_eq!(ids(&q), vec!["i0"]);
    }

    #[test]
    fn rows_that_wait_for_the_same_item_do_not_name_each_other() {
        let mut p = project(vec![
            item(0, "Sync UI (depends on pick a vendor)", State::Todo, vec![]),
            item(1, "Sync CLI, depends on pick a vendor", State::Todo, vec![]),
            item(2, "Decide: pick a vendor", State::Blocked, vec![]),
        ]);
        let q = build_queue(&p);
        assert!(q.ready.is_empty(), "{:?}", ids(&q));
        for id in ["i0", "i1"] {
            assert!(why(&q, id).starts_with("depends on a held item"));
        }
        // once it is done, neither waits for the other
        p.items[2].state = State::Done;
        assert_eq!(ids(&build_queue(&p)), ["i0", "i1"]);
        assert!(unfinished_dependency(&p.items, &p.items[0]).is_none());
        assert!(unfinished_dependency(&p.items, &p.items[1]).is_none());
    }

    #[test]
    fn a_title_that_says_depends_on_can_still_be_named() {
        let p = project(vec![
            item(
                0,
                "Ship v2, depends on Remove code that depends on the old API",
                State::Todo,
                vec![],
            ),
            item(
                1,
                "Remove code that depends on the old API",
                State::Todo,
                vec![],
            ),
        ]);
        assert_eq!(ids(&build_queue(&p)), ["i1", "i0"]);
    }

    #[test]
    fn dependencies_go_first_and_propagate_holds() {
        let q = build_queue(&project(vec![
            item(0, "Sync UI (depends on sync engine)", State::Todo, vec![]),
            item(1, "Sync engine", State::Todo, vec![]),
            item(
                2,
                "Publish (depends on code signing certificate)",
                State::Todo,
                vec![],
            ),
            item(3, "Signing certificate: buy one", State::Todo, vec![]),
            item(4, "Release notes (depends on publish)", State::Todo, vec![]),
        ]));
        assert_eq!(ids(&q), vec!["i1", "i0"]);
        assert!(why(&q, "i2").contains("certificate"));
        assert!(
            why(&q, "i4").starts_with("depends on a held item"),
            "{}",
            why(&q, "i4")
        );
    }

    fn named(name: &str, path: &str, items: Vec<Item>) -> Project {
        let mut p = project(items);
        p.name = name.into();
        p.path = path.into();
        p
    }

    #[test]
    fn cross_project_dependencies_hold_until_the_other_item_is_done() {
        let api = named(
            "api",
            "/api",
            vec![
                item(0, "Ship the v2 endpoint", State::Todo, vec![]),
                item(1, "Old thing", State::Done, vec![]),
                // waits for a page of that name, and is not the page
                item(2, "Invoices (depends on billing page)", State::Todo, vec![]),
            ],
        );
        let app = named(
            "app",
            "/app",
            vec![
                item(
                    0,
                    "Use v2 (depends on api: v2 endpoint)",
                    State::Todo,
                    vec![],
                ),
                item(
                    1,
                    "Drop legacy (depends on api: old thing)",
                    State::Todo,
                    vec![],
                ),
                item(
                    2,
                    "Other (depends on nowhere: v2 endpoint)",
                    State::Todo,
                    vec![],
                ),
                item(3, "Local (depends on use v2)", State::Todo, vec![]),
                item(4, "Self (depends on app: local)", State::Todo, vec![]),
                item(
                    5,
                    "Tidy (depends on api: billing page)",
                    State::Todo,
                    vec![],
                ),
            ],
        );
        let holds = cross_project_holds(&app, &[api.clone(), app.clone()]);
        assert_eq!(holds.len(), 1);
        assert_eq!(holds[0].id, "i0");
        assert_eq!(holds[0].reason, "depends on api: Ship the v2 endpoint");
        let mut done = api;
        done.items[0].state = State::Done;
        assert!(
            cross_project_holds(&app, &[done]).is_empty(),
            "no longer held once the other item is done"
        );
    }

    #[test]
    fn a_dependency_cycle_keeps_file_order() {
        let q = build_queue(&project(vec![
            item(
                0,
                "Alpha thing (depends on beta thing)",
                State::Todo,
                vec![],
            ),
            item(
                1,
                "Beta thing (depends on alpha thing)",
                State::Todo,
                vec![],
            ),
        ]));
        assert_eq!(ids(&q), vec!["i0", "i1"]);
    }

    /// A row as a tracker has it.
    fn read(id: &str, line: &str) -> Item {
        let role = crate::parse::role_for("ROADMAP.md").unwrap();
        let md = format!("# Roadmap\n{line}\n");
        let it = crate::parse::parse_markdown("ROADMAP.md", &md, &role).remove(0);
        Item {
            id: id.into(),
            ..it
        }
    }

    #[test]
    fn the_words_of_a_check_hold_claim_and_wait_for_nothing() {
        let checks = [
            "a manual check shows the file opens",
            "the open question is closed",
            "OQ-3 is closed",
            "it depends on Second",
            "a lawyer agrees",
        ];
        for check in checks {
            let mut p = project(vec![
                read("i0", &format!("- [ ] First (done when: {check})")),
                read("i1", "- [ ] Second"),
            ]);
            p.branches = vec![branch("claude/manual-check")];
            let q = build_queue(&p);
            assert_eq!(ids(&q), ["i0", "i1"], "{check}: {:?}", q.on_hold);
        }
    }

    #[test]
    fn a_hold_quotes_a_title_and_never_a_check() {
        let waits = read("i1", "- [ ] Paint, depends on Shed");
        let p = project(vec![
            read("i0", "- [ ] Shed, open question (done when: LLAMA)"),
            waits,
        ]);
        let q = build_queue(&p);
        assert_eq!(
            q.on_hold[1].reason,
            "depends on a held item: Shed, open question"
        );
        // nor that of another project, which can be a private one
        let mut api = project(vec![read(
            "i0",
            "- [ ] Ship the endpoint (done when: LLAMA)",
        )]);
        (api.path, api.name) = ("/r/api".into(), "api".into());
        let p = project(vec![read(
            "i0",
            "- [ ] Page, depends on api: Ship the endpoint",
        )]);
        let held = cross_project_holds(&p, &[api]);
        assert_eq!(held[0].reason, "depends on api: Ship the endpoint");
    }

    #[test]
    fn a_job_is_named_after_the_whole_row_as_before() {
        let one = read("i0", "- [ ] Docs (done when: the export opens)");
        assert_eq!(
            job_slug(&one.text).as_deref(),
            Some("docs-done-when-the-export-opens")
        );
        let other = read("i1", "- [ ] Docs (done when: the import opens)");
        let branch = "queue/docs-done-when-the-export-opens-j1a1";
        assert!(branch_names_item(branch, &one) && !branch_names_item(branch, &other));
    }

    #[test]
    fn a_branch_made_before_a_mark_was_written_still_holds_its_row() {
        let read = |md: &str| {
            let role = crate::parse::role_for("ROADMAP.md").unwrap();
            crate::parse::parse_markdown("ROADMAP.md", md, &role).remove(0)
        };
        let table = |head: &str, line: &str, row: &str| {
            read(&format!(
                "| Task |{head} Notes | Status |\n|---|{line}---|---|\n| {row} | todo |\n"
            ))
        };
        let marks = "(goal: G1) (value: medium) (effort: large)";
        for (before, after) in [
            (
                read("- [ ] Sell bread\n"),
                read(&format!("- [ ] Sell bread {marks}\n")),
            ),
            (
                read("- [ ] Export\n"),
                read(&format!("- [ ] Export {marks}\n")),
            ),
            (
                table("", "", "Sell | fresh bread"),
                table(" Value |", "---|", "Sell | medium | fresh bread"),
            ),
            (
                table("", "", "Export | –"),
                table(" Value |", "---|", "Export | medium | –"),
            ),
        ] {
            let branch = format!("queue/{}-j3a1", branch_words(branch_text(&before)));
            assert!(branch_names_item(&branch, &before), "{branch}");
            assert!(branch_names_item(&branch, &after), "{branch}");
            assert!(!branch_names_item(
                &branch,
                &read("- [ ] Sell cake (value: medium)\n")
            ));
        }
        // nor does another mark, or none, let go of it
        let (high, low) = (
            read("- [ ] Sell bread (value: high)\n"),
            read("- [ ] Sell bread (value: low)\n"),
        );
        let branch = format!("queue/{}-j3a1", branch_words(branch_text(&high)));
        assert!(
            branch_names_item(&branch, &low)
                && branch_names_item(&branch, &read("- [ ] Sell bread\n"))
        );
        let cell = |v| table(" Value |", "---|", &format!("Sell | {v} | fresh bread"));
        let branch = format!("queue/{}-j3a1", branch_words(branch_text(&cell("high"))));
        assert!(branch_names_item(&branch, &cell("medium")), "{branch}");
        // a column that is put between the task and its check, too
        let of = |rows: &str| {
            crate::parse::parse_markdown(
                "ROADMAP.md",
                &format!("# Roadmap\n{rows}"),
                &crate::parse::role_for("ROADMAP.md").unwrap(),
            )
            .remove(0)
        };
        let was = of(
            "| Task | Done when | Status |\n|---|---|---|\n| Sell bread | tests pass | todo |\n",
        );
        let now = of("| Task | Value | Done when | Status |\n|---|---|---|---|\n| Sell bread | high | tests pass | todo |\n");
        let branch = format!("queue/{}-j3a1", branch_words(branch_text(&was)));
        assert!(branch_names_item(&branch, &now), "{branch}");
        assert!(now.is_named(&was.text, std::slice::from_ref(&now)));
        let sent: Item = serde_json::from_str(&serde_json::to_string(&now).unwrap()).unwrap();
        assert!(branch_names_item(&branch, &sent), "{branch}");
        // and one that an older version named by all cells of a row
        let short = of("| ID | Value | Task | Status |\n|---|---|---|---|\n| A1 | high | Sell fresh bread | todo |\n");
        assert!(branch_names_item(
            "queue/high-sell-fresh-bread-j3a1",
            &short
        ));
        // which tells two rows apart
        let other = of("| Task | Value | Done when | Status |\n|---|---|---|---|\n| Sell bread | low | import opens | todo |\n");
        assert!(!branch_names_item(&branch, &other));
        assert!(!branch_names_item(
            &format!("queue/{}-j3a1", branch_words(branch_text(&other))),
            &now
        ));
        // a quoted mark is a word of the item, and a long text is cut after its marks are gone
        assert_eq!(
            read("- [ ] Read `(value: high)`\n").name(),
            "Read (value: high)"
        );
        for n in [44, 47, 60] {
            let long = "word ".repeat(n);
            let marked = read(&format!("- [ ] {long}end (goal: G1) (value: high)\n"));
            assert_eq!(marked.name(), read(&format!("- [ ] {long}end\n")).name());
        }
        // the words of a mark are not those of the item
        assert!(!branch_names_item("claude/high-value", &high));
        assert!(branch_names_item("claude/sell-bread", &high));
        assert!(branch_names_item("claude/sell-bread-value-high", &high));
        assert!(branch_names_item(
            "claude/export-value-high",
            &read("- [ ] Export (value: high)\n")
        ));
        assert!(!branch_names_item(
            "claude/value-high",
            &read("- [ ] Export (value: high)\n")
        ));
        assert!(branch_names_item(
            "claude/sell-fresh-bread-high",
            &cell("high")
        ));
        // an older version took them for a branch
        assert!(branch_names_item("queue/sell-bread-value-high-j3a1", &high));
        // a run log that names the item as it was called before
        let mut all = vec![high.clone(), low.clone()];
        for (n, i) in all.iter_mut().enumerate() {
            i.id = format!("i{n}");
        }
        assert!(all[0].is_named("Sell bread", &all[..1]));
        assert!(all[0].is_named("Sell bread (value: low)", &all[..1]));
        // another goal can be another row, which is gone
        let goal = |g: &str| read(&format!("- [ ] Write tests (goal: {g})\n"));
        assert!(!goal("G2").is_named("Write tests (goal: G1)", &[goal("G2")]));
        assert!(goal("G2").is_named("Write tests", &[goal("G2")]));
        let checked = read("- [ ] Sell bread (value: high) (done when: it runs)\n");
        assert!(checked.is_named(
            "Sell bread (done when: it runs)",
            std::slice::from_ref(&checked)
        ));
        // marks end no list of what a row waits for
        for row in [
            "- [x] Hut\n- [ ] Roof tiles\n- [ ] Door, depends on Hut (goal: G1) (value: high), and after Roof tiles\n",
            "| Task | Notes | Status |\n|---|---|---|\n| Hut | x | done |\n| Roof tiles | x | todo |\n| Door, depends on Hut (goal: G1) | and after Roof tiles | todo |\n",
        ] {
            let role = crate::parse::role_for("ROADMAP.md").unwrap();
            let mut rows = crate::parse::parse_markdown("ROADMAP.md", &format!("# Roadmap\n{row}"), &role);
            for (n, i) in rows.iter_mut().enumerate() {
                i.id = format!("i{n}");
            }
            let first = unfinished_dependency(&rows, &rows[2]);
            assert_eq!(first.map(|i| i.id.as_str()), Some("i1"), "{row}");
        }
        // nor does a name go on after one
        let rows = |text: &str| {
            let role = crate::parse::role_for("ROADMAP.md").unwrap();
            let mut rows =
                crate::parse::parse_markdown("ROADMAP.md", &format!("# Roadmap\n{text}"), &role);
            for (n, i) in rows.iter_mut().enumerate() {
                i.id = format!("i{n}");
            }
            rows
        };
        for row in [
            "- [ ] Hut roof\n- [ ] Door, depends on Hut roof (goal: G1) — paint walls\n- [ ] Lamp, depends on paint walls\n",
            "- [ ] Hut roof\n- [ ] Door, depends on Hut roof (goal: G1) (value: high) for the walls\n",
            "- [ ] Hut roof\n- [ ] Door, depends on Hut roof (goal: G1) (value: high) — paint walls\n",
            "| Task | Notes | Status |\n|---|---|---|\n| Hut roof | x | todo |\n| Door, depends on Hut roof (goal: G1) (value: high) | paint walls | todo |\n",
            "| Task | Notes | Status |\n|---|---|---|\n| Hut roof | x | todo |\n| Door, depends on Hut roof (goal: G1) | paint walls | todo |\n| Lamp, depends on paint walls | | todo |\n",
        ] {
            let all = rows(row);
            let first = |n: usize| unfinished_dependency(&all, &all[n]).map(|i| i.id.clone());
            assert_eq!(first(1).as_deref(), Some("i0"), "{row}");
            if all.len() > 2 {
                assert_eq!(first(2).as_deref(), Some("i1"), "{row}");
                assert!(branch_names_item("claude/paint-walls", &all[1]), "{row}");
            }
        }
        // a mark within a list makes no row the one that is named by the list
        let list = rows("- [ ] A1 Hut\n- [ ] A2 Roof\n- [ ] B1 Door, depends on A1 (value: high) and A2\n- [ ] B2 Lamp, depends on A1 and A2\n");
        let waits: Vec<_> = Named::new(&list)
            .waits_for(&list[3])
            .iter()
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(waits, ["i0", "i1"]);
        // the words of a check are not those of another item
        let export = read("- [ ] Add export (done when: tests pass)\n");
        assert!(!branch_names_item(
            "queue/add-export-tests-pass-j1a1",
            &export
        ));
        // a check tells two rows apart
        assert!(!branch_names_item(
            "queue/sell-bread-j3a1",
            &read("- [ ] Sell bread (done when: tests pass)\n")
        ));
        // a bracket that is no level tells rows apart, and a goal is no name of the row that is for it
        assert!(!branch_names_item(
            "queue/set-the-timeout-value-30s-j3a1",
            &read("- [ ] Set the timeout (value: 60s)\n")
        ));
        let rows = crate::parse::parse_markdown(
            "ROADMAP.md",
            "# Roadmap\n- [ ] Cache the scan (goal: G1)\n- [ ] Announce, depends on goal G1\n",
            &crate::parse::role_for("ROADMAP.md").unwrap(),
        );
        assert!(unfinished_dependency(&rows, &rows[1]).is_none());
        assert!(!all[0].is_named("Sell bread", &all), "two are called that");
        assert!(all[0].is_named("Sell bread (value: high)", &all));
    }

    #[test]
    fn an_approval_of_another_check_is_out_of_date() {
        let row = |check: &str| read("i0", &format!("- [ ] Ship\n  Done when: {check}"));
        let seen = row("it runs");
        let approved = |i: &Item| crate::handoff::ApprovedItem {
            id: i.id.clone(),
            text: i.text.clone(),
            hash: i.hash.clone(),
            file: i.file.clone(),
            line: i.line,
            section: i.section.clone(),
            done_when: i.done_when.clone(),
            bare: i.bare.clone(),
        };
        let sent = [approved(&seen)];
        assert!(changed_rows(std::slice::from_ref(&seen), &sent).is_empty());
        for now in [row("it flies"), row(""), read("i0", "- [ ] Ship")] {
            assert_eq!(now.hash, seen.hash);
            assert_eq!(changed_rows(&[now], &sent).len(), 1);
        }
        // words that the text, cut or not, does not hold: those after a long check, and of a cell further on
        let long = "it runs ".repeat(35);
        let staging = |on: &str| {
            read(
                "i0",
                &format!("- [ ] Move (done when: {long}) on {on} only"),
            )
        };
        let table = |task: &str| {
            let md = format!("| ID | Done when | Task | Status |\n|---|---|---|---|\n| A1 | it runs | {task} | todo |");
            read("i0", &md)
        };
        for (seen, now) in [
            (staging("staging"), staging("production")),
            (table("Export"), table("Delete all")),
        ] {
            assert_eq!((&now.hash, &now.done_when), (&seen.hash, &seen.done_when));
            let sent = [approved(&seen)];
            assert!(changed_rows(&[seen], &sent).is_empty());
            assert_eq!(changed_rows(&[now], &sent).len(), 1);
        }
    }

    #[test]
    fn a_ledger_row_names_an_item_only_by_a_title_of_its_own() {
        let one = read("i0", "- [ ] Docs (done when: the export opens)");
        let other = read("i1", "- [ ] Docs (done when: the import opens)");
        let named = |all: &[Item]| one.is_named("Docs", all);
        assert!(named(std::slice::from_ref(&one)));
        assert!(!named(&[one.clone(), other]));
        assert!(one.is_named(&one.text, &[one.clone(), read("i1", "- [ ] Docs")]));
        // a GitHub issue of the same name is no row of a tracker
        let mut issue = read("i4", "- [ ] Docs");
        issue.kind = Kind::Issue;
        assert!(one.is_named("Docs", &[one.clone(), issue]));
        // nor by a text of its own, where another has it as its title
        let done = read("i2", "- [x] Docs");
        assert!(done.is_named("Docs", std::slice::from_ref(&done)));
        assert!(!done.is_named("Docs", &[done.clone(), one.clone()]));
        assert!(!done.is_named("Docs", &[done.clone(), read("i3", "- [ ] Docs")]));
    }

    #[test]
    fn hash_tracks_the_text() {
        assert_eq!(item_hash(" a "), item_hash("a"));
        assert_ne!(item_hash("a"), item_hash("b"));
        assert_eq!(item_hash("a").len(), 16);
        assert_eq!(item_hash("a"), "af63dc4c8601ec8c"); // FNV-1a 64 of "a"
    }

    #[test]
    fn finds_a_lead_prompt() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("prompts")).unwrap();
        fs::create_dir_all(t.path().join("node_modules/x")).unwrap();
        fs::write(t.path().join("prompts/dev-lead.md"), "x").unwrap();
        fs::write(t.path().join("node_modules/x/dev-lead.md"), "x").unwrap();
        fs::write(t.path().join("README.md"), "x").unwrap();
        assert_eq!(
            find_lead_prompt(t.path()).as_deref(),
            Some("prompts/dev-lead.md")
        );
        // the run log an agent keeps sorts first, and is nearer to the root here
        fs::create_dir_all(t.path().join("build-log")).unwrap();
        fs::write(t.path().join("build-log/DEVLEAD_RUN.md"), "x").unwrap();
        fs::write(t.path().join("devlead_t4_run.md"), "x").unwrap();
        fs::write(t.path().join("DEVLEAD_RUN_LEDGER.md"), "x").unwrap();
        assert_eq!(
            find_lead_prompt(t.path()).as_deref(),
            Some("prompts/dev-lead.md")
        );
        let e = tempfile::tempdir().unwrap();
        assert_eq!(find_lead_prompt(e.path()), None);
        fs::write(e.path().join("DEVLEAD_RUN.md"), "x").unwrap();
        assert_eq!(find_lead_prompt(e.path()), None, "only a run log");
    }

    fn wt(branch: &str, status: &str, live: Option<Vec<&str>>, missing: bool) -> WorktreeInfo {
        WorktreeInfo {
            path: format!("/r/{branch}"),
            branch: Some(branch.into()),
            is_main: false,
            status: status.into(),
            reasons: vec![],
            owner: "agent".into(),
            dirty: 0,
            ahead: 1,
            behind: 0,
            last_commit_ts: 0,
            missing,
            ignored_files: vec![],
            live: live.map(|l| l.into_iter().map(String::from).collect()),
            pr: None,
            pr_state: None,
            items: vec![],
            ledger_row: None,
            evidence: None,
        }
    }

    const NOW: i64 = 100 * 86_400;

    fn aged(name: &str, days: i64) -> Branch {
        Branch {
            last_commit_ts: NOW - days * 86_400,
            ..branch(name)
        }
    }

    #[test]
    fn a_branch_claim_is_stale_when_its_worktree_is_abandoned() {
        let b = aged("claude/add-pdf-export", 1);
        assert_eq!(
            stale_reason(
                &b,
                Some(&wt(
                    "claude/add-pdf-export",
                    "ABANDONED",
                    Some(vec![]),
                    false
                )),
                NOW
            )
            .as_deref(),
            Some("its worktree is abandoned")
        );
        assert_eq!(
            stale_reason(
                &b,
                Some(&wt("claude/add-pdf-export", "ABANDONED", None, true)),
                NOW
            )
            .as_deref(),
            Some("its worktree folder is missing")
        );
        assert!(
            stale_reason(
                &b,
                Some(&wt(
                    "claude/add-pdf-export",
                    "ABANDONED",
                    Some(vec!["claude"]),
                    false
                )),
                NOW
            )
            .is_none(),
            "a program running there keeps the claim"
        );
    }

    #[test]
    fn a_branch_claim_is_stale_after_14_days_with_nothing_running() {
        let old = aged("claude/add-pdf-export", 14);
        let fresh = aged("claude/add-pdf-export", 13);
        let quiet = wt("claude/add-pdf-export", "NEEDS PUSH", Some(vec![]), false);
        assert!(stale_reason(&old, Some(&quiet), NOW)
            .unwrap()
            .starts_with("no commit for 14 days"));
        assert!(stale_reason(&fresh, Some(&quiet), NOW).is_none());
        assert!(
            stale_reason(&old, None, NOW).is_some(),
            "no worktree means nothing can be running"
        );
        assert!(
            stale_reason(
                &old,
                Some(&wt(
                    "claude/add-pdf-export",
                    "NEEDS PUSH",
                    Some(vec!["zsh"]),
                    false
                )),
                NOW
            )
            .is_none(),
            "any program in it keeps the claim"
        );
        assert!(
            stale_reason(
                &old,
                Some(&wt("claude/add-pdf-export", "NEEDS PUSH", None, false)),
                NOW
            )
            .is_none(),
            "an unchecked worktree is not read as nobody there"
        );
        assert!(
            stale_reason(&branch("claude/add-pdf-export"), None, NOW).is_none(),
            "an unknown commit date is not old"
        );
    }

    #[test]
    fn a_stale_claim_stays_on_hold_flagged_and_pull_request_claims_never_go_stale() {
        let mut p = project(vec![
            item(0, "Add export to PDF", State::Todo, vec![]),
            item(1, "Export to CSV", State::Todo, vec![13]),
            item(2, "Add dark mode", State::Todo, vec![]),
        ]);
        p.branches = vec![aged("claude/add-export-pdf", 30)];
        p.prs = vec![Pr {
            number: 13,
            title: "csv".into(),
            branch: "feature/csv".into(),
            fork: false,
            is_draft: false,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }];
        let plain = build_queue(&p);
        assert!(
            !plain.on_hold.iter().any(|h| h.stale),
            "without a worktree snapshot nothing is marked stale"
        );
        let q = build_queue_with_worktrees(&p, &[], NOW);
        assert_eq!(
            ids(&q),
            vec!["i2"],
            "a stale claim is still not ready by default"
        );
        let h = q.on_hold.iter().find(|h| h.id == "i0").unwrap();
        assert!(h.stale && h.reason.starts_with("stale claim: claimed by branch claude/add-export-pdf but no commit for 30 days"), "{}", h.reason);
        let pr = q.on_hold.iter().find(|h| h.id == "i1").unwrap();
        assert!(
            !pr.stale && pr.reason.contains("pull request #13"),
            "{}",
            pr.reason
        );
    }
}
