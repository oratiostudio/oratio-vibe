//! Where each piece of a project's work stands: approve, build, checks, review or merge. Reads nothing itself: it is given
//! the scan, what GitHub said, the sessions and the lead runner's jobs, and says for each piece what it knows that from.
//!
//! A placement is worked out, not reported. When two signs disagree, the one further along wins, and both are kept.

use crate::depends::Named;
use crate::events::CheckState;
use crate::github_watch::Look;
use crate::landed::{cites_elsewhere, names};
use crate::links::slug_of;
use crate::model::{Item, Project, State};
use crate::queue::branch_names_item;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The five steps, and `PullOpen` between two of them: a pull request whose checks are not known. In the order of the work.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    Approve,
    Build,
    PullOpen,
    Checks,
    Review,
    Merge,
}

/// How a branch or pull request was tied to a row.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum By {
    /// The row cites the pull request's number.
    Number,
    /// The pull request's title holds the row's id.
    Title,
    /// The branch's name holds the row's id.
    Branch,
    /// The branch is named with words of the row.
    Words,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "from", rename_all = "camelCase")]
pub enum What {
    #[serde(rename_all = "camelCase")]
    Row {
        state: State,
        /// It waits for another item, and what the queue says about that, if it does.
        waits: bool,
        reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Branch {
        name: String,
        worktree: bool,
        /// One of the lead runner's, which are not in this checkout.
        runner: bool,
    },
    #[serde(rename_all = "camelCase")]
    Pull {
        number: u32,
        draft: bool,
        checks: CheckState,
    },
    /// Merged, and the default branch is not known to be green with it.
    #[serde(rename_all = "camelCase")]
    Merged {
        number: u32,
        branch: CheckState,
    },
    Session(Session),
    Job(Job),
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sign {
    #[serde(flatten)]
    pub what: What,
    /// `None` when it does not say: a job that stopped at a step the runner does not name, or a row that cannot start.
    pub place: Option<Place>,
    /// `None` when it was not tied to a row by its name or number.
    pub by: Option<By>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    /// Stays the same from scan to scan, unlike `item_id`.
    pub key: String,
    /// The row, by its id in the scan that was given. `None` when the work is tied to no row.
    pub item_id: Option<String>,
    pub place: Option<Place>,
    pub signs: Vec<Sign>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub pieces: Vec<Piece>,
    /// Unfinished rows that are on hold for another reason than waiting for an item, with no sign of work.
    pub held: u32,
    /// Branches tied to no row, without a commit in two weeks, that nothing else is known of.
    pub old_branches: u32,
}

/// A Claude Code session in the project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub branch: Option<String>,
    pub pid: u32,
    pub name: String,
    /// busy | idle | waiting | unknown
    pub status: String,
    pub waiting_for: Option<String>,
}

/// A job of the lead runner for the project's repository.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    /// As the runner names it: "queued", "PR open", "needs decision" and so on.
    pub state: String,
    pub pr: Option<u32>,
    /// The state a stopped job was in before it stopped, when the runner says it.
    #[serde(default)]
    pub stopped_at: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Given {
    pub project: Project,
    /// `None` when GitHub was not asked.
    pub look: Option<Look>,
    pub sessions: Vec<Session>,
    pub jobs: Vec<Job>,
}

fn job_place(state: &str) -> Option<Place> {
    Some(match state {
        "queued" => Place::Approve,
        "launching" | "building" => Place::Build,
        "PR open" | "checks running" => Place::Checks,
        "in review" => Place::Review,
        "merged" => Place::Merge,
        // a stopped job of a runner that does not say where it stopped, and what a newer runner may say
        _ => return None,
    })
}

fn pull_place(draft: bool, checks: CheckState) -> Place {
    match checks {
        _ if draft => Place::Build,
        CheckState::Unknown => Place::PullOpen,
        CheckState::Pending | CheckState::Failed => Place::Checks,
        CheckState::Passed | CheckState::NoChecks | CheckState::Skipped => Place::Review,
    }
}

/// `id` as a whole word of a branch name, in any case: branch names are often written small.
fn in_branch(branch: &str, id: &str) -> bool {
    let (branch, id) = (branch.to_ascii_lowercase(), id.to_ascii_lowercase());
    branch.match_indices(&id).any(|(at, _)| {
        !branch[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            && !branch[at + id.len()..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
    })
}

struct Rows<'a> {
    items: &'a [Item],
    /// One row per id: the first that is not done, else the first.
    by_id: Vec<(&'a str, usize)>,
    own: Option<String>,
}

impl<'a> Rows<'a> {
    fn of(p: &'a Project) -> Self {
        let mut at: HashMap<&str, usize> = HashMap::new();
        let mut by_id: Vec<(&str, usize)> = Vec::new();
        for (ix, i) in p.items.iter().enumerate() {
            let Some(id) = i.row_id.as_deref() else {
                continue;
            };
            match at.get(id) {
                None => {
                    at.insert(id, by_id.len());
                    by_id.push((id, ix));
                }
                Some(&n) if p.items[by_id[n].1].state == State::Done => {
                    if i.state != State::Done {
                        by_id[n].1 = ix;
                    }
                }
                Some(_) => {}
            }
        }
        Rows {
            items: &p.items,
            by_id,
            own: slug_of(p),
        }
    }

    fn named(&self, is: impl Fn(&str) -> bool) -> Vec<usize> {
        let found = self.by_id.iter().filter(|(id, _)| is(id));
        found.map(|(_, ix)| *ix).collect()
    }

    fn of_number(&self, number: u32) -> Vec<usize> {
        let own: Vec<&str> = self.own.as_deref().into_iter().collect();
        (0..self.items.len())
            .filter(|ix| {
                let i = &self.items[*ix];
                i.refs.contains(&number) && !cites_elsewhere(i, &own, number)
            })
            .collect()
    }

    /// By the row's words and its id, else its words, else its id: a row's words can hold the id of another row.
    fn of_branch(&self, branch: &str) -> Vec<(usize, By)> {
        let named = self.named(|id| in_branch(branch, id));
        let worded: Vec<usize> = (0..self.items.len())
            .filter(|ix| branch_names_item(branch, &self.items[*ix]))
            .collect();
        let both = named.iter().copied().filter(|ix| worded.contains(ix));
        let both: Vec<usize> = both.collect();
        let open = worded
            .into_iter()
            .filter(|ix| self.items[*ix].state != State::Done);
        let open: Vec<usize> = open.collect();
        let (rows, by) = if !both.is_empty() {
            (both, By::Branch)
        } else if !open.is_empty() {
            (open, By::Words)
        } else {
            (named, By::Branch)
        };
        rows.into_iter().map(|ix| (ix, by)).collect()
    }
}

/// What goes on together: a branch, its pull request and the sessions on it.
#[derive(Default)]
struct Thread<'a> {
    branch: Option<&'a crate::model::Branch>,
    pulls: Vec<&'a crate::model::Pr>,
    sessions: Vec<&'a Session>,
}

#[derive(Default)]
struct Pieces {
    of_row: BTreeMap<usize, Vec<Sign>>,
    loose: Vec<(String, Vec<Sign>)>,
}

impl Pieces {
    fn add(&mut self, rows: &[(usize, By)], key: impl FnOnce() -> String, signs: Vec<Sign>) {
        for (ix, by) in rows {
            let signs = signs.iter().cloned().map(|s| Sign { by: Some(*by), ..s });
            self.of_row.entry(*ix).or_default().extend(signs);
        }
        if rows.is_empty() {
            self.loose.push((key(), signs));
        }
    }

    /// Something said of a pull request goes where that already is, else to the rows that cite its number.
    fn about(
        &mut self,
        rows: &Rows,
        number: u32,
        key: impl FnOnce() -> String,
        what: What,
        place: Option<Place>,
    ) {
        let sign = Sign {
            what,
            place,
            by: None,
        };
        let is = |signs: &&mut Vec<Sign>| {
            signs.iter().any(|s| match s.what {
                What::Pull { number: n, .. } | What::Merged { number: n, .. } => n == number,
                _ => false,
            })
        };
        let loose = self.loose.iter_mut().map(|(_, signs)| signs);
        let mut there: Vec<_> = self.of_row.values_mut().chain(loose).filter(is).collect();
        for signs in &mut there {
            signs.push(sign.clone());
        }
        if there.is_empty() {
            let tied = rows.of_number(number).into_iter();
            let tied: Vec<_> = tied.map(|ix| (ix, By::Number)).collect();
            self.add(&tied, key, vec![sign]);
        }
    }
}

pub fn build(given: &Given) -> Graph {
    let p = &given.project;
    let rows = Rows::of(p);
    let mut out = Pieces::default();
    let mut old_branches = 0;

    let default = p.default_branch.as_deref();
    let mut threads: BTreeMap<&str, Thread> = BTreeMap::new();
    let mut alone: Vec<Thread> = Vec::new();
    for b in p.branches.iter().filter(|b| !b.is_default) {
        threads.entry(&b.name).or_default().branch = Some(b);
    }
    for x in &p.prs {
        // the branch of a fork is not the one with that name here
        if x.fork || Some(x.branch.as_str()) == default || x.branch.is_empty() {
            alone.push(Thread {
                pulls: vec![x],
                ..Default::default()
            });
        } else {
            threads.entry(&x.branch).or_default().pulls.push(x);
        }
    }
    for s in &given.sessions {
        match s.branch.as_deref() {
            Some(b) if Some(b) != default => threads.entry(b).or_default().sessions.push(s),
            // on the default branch: nothing says what it works on
            _ if s.status != "idle" => alone.push(Thread {
                sessions: vec![s],
                ..Default::default()
            }),
            _ => {}
        }
    }

    let known: HashMap<u64, CheckState> = given
        .look
        .iter()
        .flat_map(|l| &l.pulls)
        .map(|c| (c.number, c.checks))
        .collect();
    let all = threads
        .into_iter()
        .map(|(b, t)| (Some(b), t))
        .chain(alone.into_iter().map(|t| (None, t)));
    for (branch, t) in all {
        let awake = t.sessions.iter().any(|s| s.status != "idle");
        let mut tied: Vec<(usize, By)> = Vec::new();
        for x in &t.pulls {
            tied.extend(
                rows.of_number(x.number)
                    .into_iter()
                    .map(|i| (i, By::Number)),
            );
            let titled = rows.named(|id| names(&x.title, id));
            tied.extend(titled.into_iter().map(|i| (i, By::Title)));
        }
        if tied.is_empty() {
            let named = branch.or(t.pulls.first().map(|x| x.branch.as_str()));
            tied.extend(named.iter().flat_map(|b| rows.of_branch(b)));
        }
        let mut seen = HashSet::new();
        tied.retain(|(ix, _)| seen.insert(*ix));
        if t.pulls.is_empty() && !awake {
            // a branch left behind by work that is done says nothing
            let named = !tied.is_empty();
            tied.retain(|(ix, _)| rows.items[*ix].state != State::Done);
            let Some(b) = t.branch else {
                continue;
            };
            if (named && tied.is_empty()) || (b.status == "merged" && b.worktree.is_none()) {
                continue;
            }
            let left = b.status == "merged" || t.sessions.is_empty();
            if tied.is_empty() && b.status != "active" && left {
                old_branches += u32::from(b.status != "merged");
                continue;
            }
        }
        let mut signs = Vec::new();
        let build = |what| Sign {
            what,
            place: Some(Place::Build),
            by: None,
        };
        if let Some(b) = t.branch {
            signs.push(build(What::Branch {
                name: b.name.clone(),
                worktree: b.worktree.is_some(),
                runner: false,
            }));
        }
        for x in &t.pulls {
            let checks = known.get(&u64::from(x.number)).copied();
            let checks = checks.unwrap_or_default();
            signs.push(Sign {
                what: What::Pull {
                    number: x.number,
                    draft: x.is_draft,
                    checks,
                },
                place: Some(pull_place(x.is_draft, checks)),
                by: None,
            });
        }
        signs.extend(
            t.sessions
                .iter()
                .map(|s| build(What::Session((*s).clone()))),
        );
        let key = || match (t.pulls.first(), branch, t.sessions.first()) {
            (Some(x), ..) => format!("pull:{}", x.number),
            (_, Some(b), _) => format!("branch:{b}"),
            (.., s) => format!("session:{}", s.map_or(0, |s| s.pid)),
        };
        out.add(&tied, key, signs);
    }

    // the lead runner's branches are in its own clone, so only their names are known
    for b in &p.runner_branches {
        let tied = rows.of_branch(b).into_iter();
        let tied: Vec<_> = tied
            .filter(|(ix, _)| rows.items[*ix].state != State::Done)
            .collect();
        if !tied.is_empty() {
            let what = What::Branch {
                name: b.clone(),
                worktree: false,
                runner: true,
            };
            let sign = Sign {
                what,
                place: Some(Place::Build),
                by: None,
            };
            out.add(&tied, String::new, vec![sign]);
        }
    }

    if let Some(l) = &given.look {
        // no result will come of a branch without checks
        let none = matches!(l.branch, CheckState::NoChecks | CheckState::Skipped);
        for m in l.merged.iter().filter(|_| !none) {
            let number = m.number as u32;
            let what = What::Merged {
                number,
                branch: l.branch,
            };
            // the scan can still list it as open
            out.about(
                &rows,
                number,
                || format!("pull:{number}"),
                what,
                Some(Place::Merge),
            );
        }
    }

    for j in given.jobs.iter().filter(|j| j.state != "done") {
        let (what, place) = (
            What::Job(j.clone()),
            job_place(j.stopped_at.as_ref().unwrap_or(&j.state)),
        );
        let key = || format!("job:{}", j.id);
        // by the pull request's number alone: the runner numbers rows in its own way
        match j.pr {
            Some(n) => out.about(&rows, n, key, what, place),
            None => out.loose.push((
                key(),
                vec![Sign {
                    what,
                    place,
                    by: None,
                }],
            )),
        }
    }

    finish(p, out, old_branches)
}

/// The rows' own signs, the keys and the order.
fn finish(p: &Project, mut out: Pieces, old_branches: u32) -> Graph {
    let ready: HashMap<&str, usize> = p
        .queue
        .ready
        .iter()
        .enumerate()
        .map(|(n, e)| (e.id.as_str(), n))
        .collect();
    let hold: HashMap<&str, &str> = p
        .queue
        .on_hold
        .iter()
        .map(|h| (h.id.as_str(), h.reason.as_str()))
        .collect();
    let named = Named::new(&p.items);
    let mut held = 0;
    let mut copies: HashMap<String, u32> = HashMap::new();
    let mut pieces: Vec<(usize, Piece)> = Vec::new();
    for (ix, i) in p.items.iter().enumerate() {
        let name = match &i.row_id {
            Some(id) => format!("row:{id}"),
            None => format!("row:{}\n{}", i.file, i.hash),
        };
        let n = copies.entry(name.clone()).or_default();
        let key = if *n == 0 {
            name
        } else {
            format!("{name}\n{n}")
        };
        *n += 1;

        let turn = ready.get(i.id.as_str()).copied();
        let reason = hold.get(i.id.as_str()).copied();
        let waits_held = reason.is_some_and(|r| r.starts_with("depends on "));
        let place = (turn.is_some() || waits_held).then_some(Place::Approve);
        let work = out.of_row.remove(&ix);
        if work.is_none() && place.is_none() {
            held += u32::from(reason.is_some());
            continue;
        }
        let mut signs = vec![Sign {
            what: What::Row {
                state: i.state,
                waits: waits_held || (turn.is_some() && !named.waits_for(i).is_empty()),
                reason: reason.map(String::from),
            },
            place,
            by: None,
        }];
        signs.extend(work.into_iter().flatten());
        let at = turn.unwrap_or(p.items.len() + ix);
        pieces.push((at, piece(key, Some(i.id.clone()), signs)));
    }
    pieces.sort_by_key(|(at, _)| *at);
    let mut pieces: Vec<Piece> = pieces.into_iter().map(|(_, x)| x).collect();
    let loose = out.loose.into_iter();
    pieces.extend(loose.map(|(key, signs)| piece(key, None, signs)));
    Graph {
        pieces,
        held,
        old_branches,
    }
}

fn piece(key: String, item_id: Option<String>, signs: Vec<Sign>) -> Piece {
    Piece {
        key,
        item_id,
        place: signs.iter().filter_map(|s| s.place).max(),
        signs,
    }
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
