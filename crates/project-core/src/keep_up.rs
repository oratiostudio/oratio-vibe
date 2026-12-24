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

/// What of the default branch the record should hold. It is read once for each: when a commit landed, and again when the
/// checks of that commit have ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    sha: String,
    ended: bool,
}

impl Head {
    pub fn of(look: &Look) -> Option<Self> {
        let ended = !matches!(look.branch, CheckState::Pending | CheckState::Unknown);
        let sha = look.branch_head.clone()?;
        Some(Head { sha, ended })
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
    let before = record::log_of(q.data_dir, q.project)?;
    if holds(&before, q.head) {
        return Ok(Kept::Known);
    }
    // a new record begins with the newest page, as when the view is opened for the first time
    let known = record::coverage(&before, true, now()).last().map(|s| s.to);
    let had = shas(&before);
    let mut from: Option<String> = None;
    for _ in 0..MOST_PAGES {
        let page = read(from.as_deref())?;
        if !(q.go)() {
            return Ok(Kept::Stopped);
        }
        if !matches!(page.github, "ok" | "partial") {
            // what git alone tells is not what landed since: the view shows it, the record waits for GitHub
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
        let log = record::log_of(q.data_dir, q.project)?;
        // a page GitHub answered in part covers nothing, so there a change that was recorded before has to do
        let met = page.github == "partial" && page.rows.iter().any(|r| had.contains(&r.sha));
        let joined = known.is_none_or(|known| {
            let spans = record::coverage(&log, true, now());
            met || spans.last().is_some_and(|s| s.from <= known)
        });
        match page.older {
            Some(older) if !joined => from = Some(older),
            _ => break,
        }
    }
    Ok(Kept::Saved)
}

fn shas(log: &Log) -> HashSet<String> {
    let known = record::entries(log).0;
    let known = known.into_iter().filter(|c| c.facts.how.kind != "unknown");
    known.map(|c| c.facts.sha).collect()
}

/// Whether the record has this commit, and how its checks ended if they have.
fn holds(log: &Log, head: &Head) -> bool {
    record::entries(log).0.iter().any(|c| {
        let f = &c.facts;
        let has = f.sha == head.sha || f.also.contains(&head.sha);
        // with a pull request its own checks stand in `checks`, and those of the commit it became in `after_open`
        let open = f.checks == "pending" || f.after_open.as_deref() == Some("pending");
        has && f.how.kind != "unknown" && !(head.ended && open)
    })
}

#[cfg(test)]
#[path = "keep_up_tests.rs"]
mod tests;
