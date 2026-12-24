//! What landed in a period, for the briefing on Home (docs/specs/always-on.md, AO10): facts from the permanent record of
//! each project, counted and listed, with how far the record reaches. Nothing is asked of GitHub and nothing is written.

use crate::activity::parse_iso;
use crate::record::{self, HowFact, Log};
use crate::Project;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Changes listed for one project. The counts are of all.
const MOST: usize = 30;
/// Landing times given for one project, for the chart of a period.
const TIMES: usize = 5_000;

/// A project the briefing is about.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Of {
    pub path: String,
    /// The newest commit of the default branch on GitHub, when it is known.
    pub head: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub sha: String,
    /// Repository text.
    pub title: String,
    pub when: i64,
    pub how: HowFact,
    pub attention: Vec<&'static str>,
    /// The last spot check: `pass` or `fail`.
    pub verdict: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    pub path: String,
    /// Newest first, the first [`MOST`].
    pub changes: Vec<Brief>,
    pub total: u32,
    /// When each counted change landed, newest first, the first [`TIMES`].
    pub times: Vec<i64>,
    /// Those with something that needs a look, and no spot check that passed them.
    pub flagged: u32,
    /// The last time GitHub was read, in seconds; `None` when it never was.
    pub read_to: Option<i64>,
    /// When the newest recorded change landed, also before the period.
    pub newest: Option<i64>,
    /// Nothing between the start of the period and `read_to` is missing.
    pub whole: bool,
    /// The record holds the newest commit there is.
    pub current: bool,
    pub error: Option<String>,
}

/// What landed since `since`, one answer for each project asked about, in the same order.
pub fn moved(data_dir: &Path, projects: &[Of], since: i64, now: i64) -> Vec<Moved> {
    projects
        .iter()
        .map(|p| {
            let project = Project {
                path: p.path.clone(),
                ..Default::default()
            };
            match record::log_of(data_dir, &project) {
                Ok(log) => of_log(p, &log, since, now),
                Err(e) => Moved {
                    path: p.path.clone(),
                    error: Some(e),
                    ..Default::default()
                },
            }
        })
        .collect()
}

fn of_log(p: &Of, log: &Log, since: i64, now: i64) -> Moved {
    let all = record::entries(log).0;
    let current = p.head.as_ref().is_some_and(|h| {
        all.iter()
            .any(|c| c.facts.sha == *h || c.facts.also.contains(h))
    });
    let newest = all.iter().filter_map(|c| c.facts.when).max();
    let mut changes: Vec<Brief> = all
        .into_iter()
        .filter(|c| c.facts.part_of.is_none())
        .filter_map(|c| {
            let when = c.facts.when.or_else(|| parse_iso(&c.recorded_at))?;
            // a commit can carry a date that is still to come
            (when >= since).then(|| Brief {
                sha: c.facts.sha,
                title: c.facts.title,
                when: when.min(now),
                how: c.facts.how,
                attention: c.attention,
                verdict: c.verdicts.last().map(|s| s.verdict.verdict.clone()),
            })
        })
        .collect();
    changes.sort_by_key(|c| std::cmp::Reverse(c.when));
    let total = changes.len() as u32;
    let flagged = |c: &&Brief| match c.verdict.as_deref() {
        Some("pass") => false,
        Some(_) => true,
        None => !c.attention.is_empty(),
    };
    let flagged = changes.iter().filter(flagged).count() as u32;
    let times = changes.iter().take(TIMES).map(|c| c.when).collect();
    changes.truncate(MOST);
    let last = record::coverage(log, true, now).pop();
    Moved {
        path: p.path.clone(),
        changes,
        total,
        times,
        flagged,
        read_to: last.map(|s| s.to),
        newest: newest.map(|t| t.min(now)),
        whole: last.is_some_and(|s| s.from <= since) && !log.truncated && log.damaged.is_empty(),
        current,
        error: None,
    }
}

#[cfg(test)]
#[path = "briefing_tests.rs"]
pub(crate) mod tests;
