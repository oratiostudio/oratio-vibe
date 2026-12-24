//! Spot checks (managed program spec 5.2): which recorded changes a person should look at, and what they said.
//!
//! Every flagged change is picked, plus a fixed share of the rest. The share is chosen from the commit id, so reading
//! again never changes the pick. Settings and verdicts are lines of the permanent record ([`crate::record`]): a verdict
//! is never edited, only followed by a newer one. Nothing is written to a repository or to GitHub.
//!
//! A change whose flags cannot be told, because something about it was not read, is listed as such and never counted as
//! fine.

use crate::activity::parse_iso;
use crate::landed::slug_of;
use crate::model::Project;
use crate::record::{self, Change, Log, Status};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

/// The share of unflagged changes sampled when the owner has not chosen another (decided on 2026-12-23).
pub const DEFAULT_RATE: u8 = 10;
/// Decided changes sent to the window; all are counted.
const MAX_DONE: usize = 100;
const MAX_NOTE: usize = 2_000;
/// The most days back that earlier changes can be asked for.
const MAX_DAYS: u16 = 365;
const DAY: i64 = 86_400;

/// One line of kind `spotChecks`: from then on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub on: bool,
    /// Percent of the unflagged changes.
    pub rate: u8,
    /// Also what landed from this time on, in seconds since the Unix epoch, where nothing was in force then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<i64>,
}

/// One line of kind `verdict`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub sha: String,
    /// `pass` or `fail`.
    pub verdict: String,
    /// The owner's own words. Private text.
    #[serde(default)]
    pub note: String,
    /// The sampling rate that applied to the change.
    pub rate: u8,
    /// Why it was picked: `flagged`, `unclear`, `sample`, `regrouped` or `decided`.
    pub why: String,
    /// The flags it had.
    #[serde(default)]
    pub flags: Vec<String>,
    /// What was not known about it.
    #[serde(default)]
    pub unknown: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub at: String,
    #[serde(flatten)]
    pub verdict: Verdict,
}

/// A change picked for a spot check.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    /// Its verdicts include those on commits that were later grouped into it.
    pub change: Change,
    pub why: &'static str,
    pub rate: u8,
    pub flags: Vec<String>,
    pub unknown: Vec<&'static str>,
    /// No verdict on the whole change yet, or a flag appeared after the last one.
    pub waiting: bool,
    pub url: Option<String>,
}

/// A period while spot checks were on that no read covered, in seconds since the Unix epoch.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread {
    pub from: i64,
    pub to: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub on: bool,
    pub rate: u8,
    /// When they were last switched on, while they are on.
    pub since: Option<String>,
    /// Earlier changes were asked for too, from this time on, in seconds since the Unix epoch. While they are on.
    pub from: Option<i64>,
    /// When the newest recorded change landed.
    pub last_landed: Option<i64>,
    /// Waiting for a verdict, newest first.
    pub queue: Vec<Pick>,
    /// With a verdict, newest first: the first [`MAX_DONE`].
    pub done: Vec<Pick>,
    pub passed: u32,
    pub failed: u32,
    /// Landed while spot checks were on, fully read, and not picked.
    pub not_picked: u32,
    pub unread: Vec<Unread>,
    pub status: Status,
}

pub(crate) fn valid_setting(data: &serde_json::Value) -> bool {
    Setting::deserialize(data).is_ok_and(|s| s.rate <= 100)
}

pub(crate) fn valid_verdict(data: &serde_json::Value) -> bool {
    Verdict::deserialize(data)
        .is_ok_and(|v| !v.sha.is_empty() && matches!(v.verdict.as_str(), "pass" | "fail"))
}

/// Whether the commit falls in the sample: the first 32 bits of its id, modulo 100, below the rate. An id that cannot be
/// read that way is picked.
fn sampled(sha: &str, rate: u8) -> bool {
    sha.get(..8)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .is_none_or(|n| n % 100 < u32::from(rate))
}

/// Every setting with when it was made, in order.
pub(crate) fn settings(log: &Log) -> Vec<(String, Setting)> {
    log.events
        .iter()
        .filter(|e| e.kind == "spotChecks")
        .filter_map(|e| Some((e.at.clone(), Setting::deserialize(&e.data).ok()?)))
        .collect()
}

/// The rate for what landed at `t`: that of the setting in force then or, where spot checks were off, of the first later
/// one that reaches back to it. So asking for earlier changes never moves a pick that was already made.
pub(crate) fn in_force(settings: &[(String, Setting)], t: i64) -> Option<u8> {
    let made = |at: &str| parse_iso(at);
    settings
        .iter()
        .rfind(|(at, _)| made(at).is_some_and(|a| a <= t))
        .filter(|(_, s)| s.on)
        .or_else(|| {
            settings.iter().find(|(at, s)| {
                s.on && s.from.is_some_and(|f| f <= t) && made(at).is_some_and(|a| t < a)
            })
        })
        .map(|(_, s)| s.rate)
}

/// The change's flags, with each kind of risky file on its own.
fn flags(c: &Change) -> Vec<String> {
    let mut out: Vec<String> = c
        .attention
        .iter()
        .filter(|a| **a != "riskyFiles")
        .map(|a| a.to_string())
        .collect();
    out.extend(c.facts.files.iter().flat_map(|f| f.flags.keys().cloned()));
    out
}

/// What is not known that could have put a flag on the change.
fn unknown(c: &Change) -> Vec<&'static str> {
    let f = &c.facts;
    let mut out = Vec::new();
    if !matches!(f.how.kind.as_str(), "pull" | "direct" | "otherBranch") {
        out.push("how");
    }
    match f.checks.as_str() {
        "passed" | "failed" | "cancelled" | "none" => {}
        "pending" => out.push("checksPending"),
        _ => out.push("checks"),
    }
    match f.after_open.as_deref() {
        None => {}
        Some("pending") => out.push("afterPending"),
        Some(_) => out.push("after"),
    }
    match &f.files {
        None => out.push("files"),
        Some(x) if x.state != "checked" => out.push("filesPartial"),
        _ => {}
    }
    out
}

fn url(slug: Option<&str>, c: &Change) -> Option<String> {
    let (slug, f) = (slug?, &c.facts);
    match (f.how.kind.as_str(), f.how.number) {
        ("pull", Some(n)) => Some(format!("https://github.com/{slug}/pull/{n}")),
        _ => f
            .sha
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
            .then(|| format!("https://github.com/{slug}/commit/{}", f.sha)),
    }
}

/// What was said about commits before they were seen to be part of one change.
#[derive(Default)]
struct Earlier {
    verdicts: Vec<Said>,
    /// When the last of its commits was grouped into it.
    grouped: i64,
}

/// By the commit id of the change that the commits now belong to.
fn earlier(changes: &[Change]) -> HashMap<String, Earlier> {
    let part_of: HashMap<&str, &str> = changes
        .iter()
        .filter_map(|c| Some((c.facts.sha.as_str(), c.facts.part_of.as_deref()?)))
        .collect();
    let mut out: HashMap<String, Earlier> = HashMap::new();
    for c in changes {
        let mut head = c.facts.sha.as_str();
        // the file can be edited by hand, so a ring of commits must not go on for ever
        for _ in 0..part_of.len() {
            match part_of.get(head) {
                Some(next) => head = next,
                None => break,
            }
        }
        if head == c.facts.sha || part_of.contains_key(head) {
            continue;
        }
        let e = out.entry(head.to_string()).or_default();
        e.verdicts.extend(c.verdicts.iter().cloned());
        let grouped = c
            .corrections
            .iter()
            .filter(|x| x.changes.contains_key("partOf"))
            .filter_map(|x| parse_iso(&x.at));
        e.grouped = grouped.fold(e.grouped, i64::max);
    }
    out
}

/// Every change picked, newest first, and how many that landed while spot checks were on were not.
pub(crate) fn picks(log: &Log, slug: Option<&str>) -> (Vec<Pick>, u32) {
    let settings = settings(log);
    let mut not_picked = 0;
    let mut out = Vec::new();
    let changes = record::entries(log).0;
    let mut earlier = earlier(&changes);
    for mut change in changes {
        if change.facts.part_of.is_some() {
            continue;
        }
        let before = earlier.remove(&change.facts.sha).unwrap_or_default();
        // a verdict given before all its commits were known was not about the whole change
        let whole = change
            .verdicts
            .last()
            .filter(|v| parse_iso(&v.at).is_some_and(|t| t >= before.grouped))
            .map(|v| v.verdict.clone());
        change.verdicts.extend(before.verdicts);
        change.verdicts.sort_by_key(|v| parse_iso(&v.at));
        let last = change.verdicts.last().map(|v| v.verdict.rate);
        let Some(rate) = in_force(&settings, change.time()).or(last) else {
            continue;
        };
        let (flags, unknown) = (flags(&change), unknown(&change));
        let why = if !flags.is_empty() {
            "flagged"
        } else if !unknown.is_empty() {
            "unclear"
        } else if whole.is_none() && last.is_some() {
            "regrouped"
        } else if sampled(&change.facts.sha, rate) {
            "sample"
        } else if last.is_some() {
            // it was picked when it was looked at; what is known since does not take the verdict away
            "decided"
        } else {
            not_picked += 1;
            continue;
        };
        let waiting = whole.is_none_or(|v| flags.iter().any(|f| !v.flags.contains(f)));
        out.push(Pick {
            url: url(slug, &change),
            change,
            why,
            rate,
            flags,
            unknown,
            waiting,
        });
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.change.time()));
    (out, not_picked)
}

/// The parts of the periods with spot checks on that no read covered, up to the last read.
fn unread(log: &Log, now: i64) -> Vec<Unread> {
    let spans = record::coverage(log, false, now);
    let Some(last) = spans.iter().map(|s| s.to).max() else {
        return vec![];
    };
    let settings = settings(log);
    let mut periods: Vec<(i64, i64)> = Vec::new();
    for (i, (at, s)) in settings.iter().enumerate() {
        let Some(start) = parse_iso(at).filter(|_| s.on) else {
            continue;
        };
        let end = settings
            .get(i + 1)
            .and_then(|(at, _)| parse_iso(at))
            .map_or(last, |e| e.min(last));
        periods.push((s.from.map_or(start, |f| f.min(start)), end));
    }
    periods.sort_unstable();
    let mut out = Vec::new();
    // up to where earlier periods were looked at, so that none is said twice
    let mut done = i64::MIN;
    for (start, end) in periods {
        let mut from = start.max(done);
        for span in &spans {
            if span.from > from && from < end {
                out.push(Unread {
                    from,
                    to: span.from.min(end),
                });
            }
            from = from.max(span.to);
        }
        done = done.max(end);
    }
    out
}

fn review_of(
    path: &Path,
    project: &Project,
    log: &Log,
    warning: Option<String>,
    now: i64,
) -> Review {
    let settings = settings(log);
    let current = settings.last().map(|(_, s)| *s);
    let on = current.is_some_and(|s| s.on);
    // a new rate is not a new start
    let started = settings
        .iter()
        .rposition(|(_, s)| !s.on)
        .map_or(0, |i| i + 1);
    let (all, not_picked) = picks(log, slug_of(project).as_deref());
    let (queue, mut done): (Vec<Pick>, Vec<Pick>) = all.into_iter().partition(|p| p.waiting);
    let said = |word: &str| {
        done.iter()
            .filter(|p| {
                p.change
                    .verdicts
                    .last()
                    .is_some_and(|v| v.verdict.verdict == word)
            })
            .count() as u32
    };
    let (passed, failed) = (said("pass"), said("fail"));
    done.truncate(MAX_DONE);
    Review {
        on,
        rate: current.map_or(DEFAULT_RATE, |s| s.rate),
        from: settings
            .iter()
            .skip(started)
            .filter(|_| on)
            .filter_map(|(_, s)| s.from)
            .min(),
        last_landed: record::entries(log)
            .0
            .iter()
            .filter(|c| c.facts.part_of.is_none())
            .filter_map(|c| c.facts.when)
            .max(),
        since: settings
            .get(started)
            .filter(|_| on)
            .map(|(at, _)| at.clone()),
        queue,
        done,
        passed,
        failed,
        not_picked,
        unread: unread(log, now),
        status: record::status_of(path, log, warning),
    }
}

/// What waits for a spot check and what was said, from the record alone. Works offline.
pub fn review(data_dir: &Path, project: &Project, now: i64) -> Result<Review, String> {
    let (path, log, warning) = record::open_record(data_dir, project, now)?;
    Ok(review_of(&path, project, &log, warning, now))
}

/// Switch spot checks on or off, or change the rate, from now on. `days` also asks for what landed in the days before.
pub fn set(
    data_dir: &Path,
    project: &Project,
    on: bool,
    rate: u8,
    days: Option<u16>,
    now: i64,
) -> Result<Review, String> {
    if rate > 100 {
        return Err("the sampling rate is a percentage from 0 to 100".into());
    }
    if days.is_some_and(|d| !on || d == 0 || d > MAX_DAYS) {
        return Err(format!(
            "earlier changes can be asked for from 1 to {MAX_DAYS} days back, with spot checks on"
        ));
    }
    let setting = Setting {
        on,
        rate,
        from: days.map(|d| now - i64::from(d) * DAY),
    };
    let path = record::record_file(data_dir, project);
    let log = record::add_line(&path, now, |log| {
        let same = setting.from.is_none()
            && settings(log)
                .last()
                .is_some_and(|(_, s)| (s.on, s.rate) == (on, rate));
        Ok((!same).then(|| ("spotChecks", json!(setting))))
    })?;
    Ok(review_of(&path, project, &log, None, now))
}

/// Control and direction characters are shown as "?"; line breaks stay.
pub(crate) fn clean_note(s: &str) -> String {
    s.trim()
        .replace("\r\n", "\n")
        .split('\n')
        .map(crate::pull_view::plain_text)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(MAX_NOTE)
        .collect()
}

/// Save what the owner says about one picked change. `seen` is the flags the window showed: a change that got another
/// flag since then is refused, so nobody passes something they were not shown.
pub fn decide(
    data_dir: &Path,
    project: &Project,
    sha: &str,
    verdict: &str,
    note: &str,
    seen: &[String],
    now: i64,
) -> Result<Review, String> {
    if !matches!(verdict, "pass" | "fail") {
        return Err("a spot check is pass or fail".into());
    }
    if note.chars().count() > MAX_NOTE {
        return Err(format!("the note is longer than {MAX_NOTE} characters"));
    }
    let path = record::record_file(data_dir, project);
    let log = record::add_line(&path, now, |log| {
        let pick = picks(log, None)
            .0
            .into_iter()
            .find(|p| p.change.facts.sha == sha)
            .ok_or("this change is not picked for a spot check")?;
        if pick.flags.iter().any(|f| !seen.contains(f)) {
            return Err("this change has a new flag since it was shown; look at it again".into());
        }
        let line = Verdict {
            sha: sha.to_string(),
            verdict: verdict.to_string(),
            note: clean_note(note),
            rate: pick.rate,
            why: pick.why.to_string(),
            flags: pick.flags,
            unknown: pick.unknown.iter().map(|u| u.to_string()).collect(),
        };
        Ok(Some(("verdict", json!(line))))
    })?;
    Ok(review_of(&path, project, &log, None, now))
}

#[cfg(test)]
#[path = "spot_tests.rs"]
mod tests;
