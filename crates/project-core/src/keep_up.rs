//! Keeping the record of what landed up to date while nobody looks at the Landed view (docs/specs/always-on.md, AO9). The
//! watcher asks for it when the default branch has moved. What is read and what is written are the Landed view's own
//! ([`crate::landed`], [`crate::record`]): `git` and `gh` queries, and lines added to the record in the app's data folder.

use crate::events::CheckState;
use crate::github_watch::Look;
use crate::landed::{self, Landed};
use crate::record::{self, Log};
use crate::saved::Store;
use crate::Project;
use std::collections::HashSet;
use std::path::Path;

/// Pages read in one go to reach what is recorded already. After a longer absence the record keeps a gap, which it names.
const MOST_PAGES: usize = 10;

/// The newest commit of the default branch, and how its checks stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    sha: String,
    checks: CheckState,
}

impl Head {
    pub fn of(look: &Look) -> Option<Self> {
        Some(Head {
            sha: look.branch_head.clone()?,
            checks: look.branch,
        })
    }
}

pub struct Ask<'a> {
    pub project: &'a Project,
    pub data_dir: &'a Path,
    pub head: &'a Head,
    /// Asked before every query. Once it says no nothing more is asked, and what was not saved yet is not.
    pub go: &'a (dyn Fn() -> bool + Sync),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The record had it already.
    Known,
    Saved,
    /// Told to stop.
    Stopped,
}

/// Save what landed since the last read. `Err` says why it could not, in fixed words or with a path of this computer.
pub fn keep_up(q: &Ask) -> Result<Kept, String> {
    let store = Store {
        data_dir: q.data_dir,
        fresh: false,
    };
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    };
    let read = |from: Option<&str>| landed::read_while(q.project, from, store, q.go);
    keep_up_with(q, &read, &now)
}

type Read<'a> = dyn Fn(Option<&str>) -> Result<Landed, String> + 'a;

fn keep_up_with(q: &Ask, read: &Read, now: &dyn Fn() -> i64) -> Result<Kept, String> {
    let mut log = record::log_of(q.data_dir, q.project)?;
    let mut from = None;
    if holds(&log, q.head) {
        // a read that was broken off, or a list that was opened, can have left out what is between
        match record::unfinished(&log, MOST_PAGES, now()) {
            Some(older) => from = Some(older),
            None => return Ok(Kept::Known),
        }
    }
    let before = shas(&log);
    let mut asked = HashSet::new();
    while asked.len() < MOST_PAGES && asked.insert(from.clone()) {
        let page = read(from.as_deref());
        if !(q.go)() {
            return Ok(Kept::Stopped);
        }
        let page = page?;
        if !matches!(page.github, "ok" | "partial") {
            // what git alone tells is not how it landed: the view shows it, the record waits for GitHub
            return Err(page
                .notes
                .first()
                .copied()
                .unwrap_or("GitHub could not be read")
                .into());
        }
        let said = record::record_page(q.data_dir, q.project, &page, from.as_deref(), now());
        if let Some(why) = said.warning {
            return Err(why);
        }
        log = record::log_of(q.data_dir, q.project)?;
        let next = record::unfinished(&log, MOST_PAGES, now());
        // the dates of commits pushed without a pull request can lie before the last read, so dates alone do not show
        // that the pages meet: a commit that was saved before does
        let met = before.is_empty() || page.rows.iter().any(|r| before.contains(&r.sha));
        from = match next {
            Some(older) if !asked.contains(&Some(older.clone())) => Some(older),
            // a page whose dates add nothing is passed over
            None if met => break,
            _ => page.older,
        };
        if from.is_none() || page.rows.is_empty() {
            break;
        }
    }
    Ok(Kept::Saved)
}

/// The changes GitHub has told about.
fn shas(log: &Log) -> HashSet<String> {
    let known = record::entries(log).0.into_iter();
    let known = known.filter(|c| c.facts.how.kind != "unknown");
    known.map(|c| c.facts.sha).collect()
}

/// Whether the record has this commit and all there is to know of its checks.
fn holds(log: &Log, head: &Head) -> bool {
    use CheckState::{Failed, NoChecks, Passed, Skipped};
    let ended = matches!(head.checks, Failed | NoChecks | Passed | Skipped);
    record::entries(log).0.iter().any(|c| {
        let f = &c.facts;
        let has = f.sha == head.sha || f.also.contains(&head.sha);
        // with a pull request its own checks stand in `checks`, and those of the commit it became beside them
        let open = f.checks == "pending" || f.after_open.as_deref() == Some("pending");
        // the first look can come before the checks were even listed
        let late = match head.checks {
            Failed => {
                let bad = matches!(f.checks.as_str(), "failed" | "cancelled");
                !bad && f.failed_after_merge != Some(true) && f.cancelled_after_merge != Some(true)
            }
            Passed if f.how.kind == "pull" => {
                f.checks != "failed" && f.failed_after_merge.is_none()
            }
            Passed => f.checks == "none",
            _ => false,
        };
        has && f.how.kind != "unknown" && !(ended && open) && !late
    })
}

#[cfg(test)]
#[path = "keep_up_tests.rs"]
mod tests;
