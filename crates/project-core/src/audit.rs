//! "Export audit record": the permanent record ([`crate::record`]) for a range of days, as Markdown or CSV, written to
//! `<app data>/audit-exports/`, which "delete every cost record" does not touch. Built from the record alone, so it
//! works offline.
//!
//! It never implies that it is complete: periods no read covered, history older than the record, facts that were not
//! checked and damaged lines are all written into the file. Titles are repository text and are withheld unless the
//! caller says the repository's text is open, by the rule of every export ([`crate::share::root_text_open`]).

use crate::activity::parse_iso;
use crate::edit_items;
use crate::export::{self, csv_cell, md_cell, Format};
use crate::guardrails;
use crate::handoff::iso_utc;
use crate::launches;
use crate::model::Project;
use crate::project_draft;
use crate::record::{self, Approval, Change, Correction, Log};
use crate::share::WITHHELD;
use crate::spot;
use crate::survey;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Said in every export.
pub const WHAT_IT_IS: &str = "This is the record one computer kept of what the app read while it was open. It is not tamper-proof: anyone who can use this computer account can edit it. It is not proof that nothing else happened, and it is not a review of the changes. Checks and reviews are as GitHub showed them when they were read.";
/// Said beside spot checks.
const WHAT_A_PASS_IS: &str = "A spot check that passed records that someone using this computer looked at the change, not that it is correct. Changes that were not picked were not looked at.";
/// Said beside the sessions.
const WHAT_A_SESSION_IS: &str = "A change names a session when its pull request has the line that the session was asked for. A session can leave the line out and anyone can type it. An inferred change has no such line: it names an item the session was given and landed later. Sessions started elsewhere are not listed.";
pub(crate) const NOT_ENCRYPTED: &str =
    "This file is not encrypted. Anyone who can read it, or who you send it to, can read what is in it.";

/// The days asked for, in the owner's own time zone. The window turns the local days into instants, so that a change
/// of clocks inside the range is handled by the system that knows the zone.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    /// First day, `YYYY-MM-DD`; `None` from the beginning.
    pub from_day: Option<String>,
    /// Last day, included; `None` to now.
    pub to_day: Option<String>,
    /// Local midnight at the start of `from_day`, in seconds since the Unix epoch.
    pub from_secs: Option<i64>,
    /// Local midnight at the end of `to_day`.
    pub to_secs: Option<i64>,
    /// IANA name, for example `Europe/Lisbon`.
    pub time_zone: String,
}

fn utc_midnight(day: &str) -> Option<i64> {
    let digits = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !digits {
        return None;
    }
    let secs = parse_iso(&format!("{day}T00:00:00Z"))?;
    iso_utc(secs).starts_with(day).then_some(secs)
}

impl Range {
    /// Before, in or after the range.
    fn side(&self, at: i64) -> Ordering {
        if self.holds(at) {
            Ordering::Equal
        } else if self.from_secs.is_some_and(|from| at < from) {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let zone = &self.time_zone;
        if zone.is_empty()
            || zone.len() > 64
            || !zone
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_+-/:".contains(c))
        {
            return Err("that is not a time zone".into());
        }
        // a local midnight is within a day of the same date's midnight in UTC
        let near = |day: &Option<String>, secs: Option<i64>, after: i64| match (day, secs) {
            (None, None) => true,
            (Some(d), Some(s)) => utc_midnight(d).is_some_and(|m| (s - m - after).abs() <= 93_600),
            _ => false,
        };
        if !near(&self.from_day, self.from_secs, 0) || !near(&self.to_day, self.to_secs, 86_400) {
            return Err("that is not a date range".into());
        }
        if matches!((self.from_secs, self.to_secs), (Some(a), Some(b)) if a >= b) {
            return Err("the first day is after the last".into());
        }
        Ok(())
    }

    pub(crate) fn holds(&self, t: i64) -> bool {
        self.from_secs.is_none_or(|a| t >= a) && self.to_secs.is_none_or(|b| t < b)
    }

    pub(crate) fn words(&self) -> String {
        if self.from_day.is_none() && self.to_day.is_none() {
            return format!("everything recorded, time zone {}", self.time_zone);
        }
        let day = |d: &Option<String>, open: &str| d.clone().unwrap_or_else(|| open.to_string());
        let at = |s: Option<i64>| s.map_or_else(|| "no limit".to_string(), iso_utc);
        format!(
            "{} to {} (both days included), time zone {}; in UTC from {} up to {}",
            day(&self.from_day, "the beginning of the record"),
            day(&self.to_day, "now"),
            self.time_zone,
            at(self.from_secs),
            at(self.to_secs),
        )
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    pub path: String,
    pub changes: u32,
    pub approvals: u32,
    pub gaps: u32,
    pub damaged: u32,
    /// Titles were left out.
    pub redacted: bool,
}

struct Report<'a> {
    project: &'a str,
    version: &'a str,
    generated: String,
    range: String,
    changes: Vec<Change>,
    /// Commits later seen as part of one of the changes: not changes of their own, but their corrections are listed.
    grouped: Vec<Change>,
    approvals: Vec<Approval>,
    gaps: Vec<String>,
    unchecked: Vec<(String, String)>,
    spot_checks: Vec<SpotLine>,
    guardrails: Vec<(String, String)>,
    survey: Vec<(String, String)>,
    /// When, and which files the app created in the project.
    created: Vec<(String, String)>,
    /// When, and what the owner changed in a tracker file from the app.
    edits: Vec<(String, String)>,
    /// When, the commit it started from, and what is known of it.
    sessions: Vec<(String, String, String)>,
    log: &'a Log,
    /// Why titles are left out.
    withheld: Option<&'static str>,
}

/// One line about spot checks: when, the commit, and what was said or set.
struct SpotLine {
    at: String,
    sha: String,
    detail: String,
}

pub(crate) fn spot_flag_words(flag: &str) -> &str {
    match flag {
        "straight" => "no pull request into the default branch",
        "checksFailed" => "checks failed",
        "checksCancelled" => "checks were cancelled",
        "noChecks" => "no checks ran",
        "failedAfterMerge" => "failed after merge",
        other => other,
    }
}

fn spot_unknown_words(what: &str) -> &str {
    match what {
        "how" => "how it landed",
        "checksPending" => "checks not finished",
        "files" => "changed files",
        "filesPartial" => "some changed files",
        "after" => "checks on the merged commit",
        "afterPending" => "checks on the merged commit not finished",
        other => other,
    }
}

/// Every setting, the verdicts on the changes listed, and the picked changes still waiting for one.
fn spot_lines(log: &Log, changes: &[Change], grouped: &[Change], redact: bool) -> Vec<SpotLine> {
    let join = |list: &[String], say: fn(&str) -> &str| {
        let words: Vec<&str> = list.iter().map(|x| say(x)).collect();
        crate::pull_view::shown(&words.join(", "))
    };
    let mut out: Vec<SpotLine> = spot::settings(log)
        .into_iter()
        .map(|(at, s)| SpotLine {
            at,
            sha: String::new(),
            detail: if s.on {
                let back = s.from.map_or_else(String::new, |f| {
                    format!(", also for what landed from {}", iso_utc(f))
                });
                format!(
                    "spot checks on: every flagged change and {}% of the rest{back}",
                    s.rate
                )
            } else {
                "spot checks off".into()
            },
        })
        .collect();
    for c in changes.iter().chain(grouped) {
        for (n, said) in c.verdicts.iter().enumerate() {
            let v = &said.verdict;
            let mut detail = if v.verdict == "pass" {
                "passed"
            } else {
                "failed"
            }
            .to_string();
            if n + 1 < c.verdicts.len() {
                detail.push_str(" (a later verdict replaces this one)");
            }
            if !v.flags.is_empty() {
                detail.push_str(&format!("; flags: {}", join(&v.flags, spot_flag_words)));
            }
            if !v.unknown.is_empty() {
                detail.push_str(&format!(
                    "; not known at the time: {}",
                    join(&v.unknown, spot_unknown_words)
                ));
            }
            if v.why == "sample" {
                detail.push_str(&format!("; picked by the {}% sample", v.rate));
            }
            if !v.note.is_empty() {
                let note = if redact { WITHHELD } else { &v.note };
                detail.push_str(&format!("; note: {}", note.replace('\n', " ")));
            }
            out.push(SpotLine {
                at: said.at.clone(),
                sha: c.facts.sha.clone(),
                detail,
            });
        }
    }
    for p in spot::picks(log, None).0.iter().filter(|p| p.waiting) {
        if changes.iter().any(|c| c.facts.sha == p.change.facts.sha) {
            out.push(SpotLine {
                at: String::new(),
                sha: p.change.facts.sha.clone(),
                detail: match p.why {
                    "flagged" => "picked and waiting for a spot check: flagged",
                    "unclear" => "waiting for a spot check: could not be checked in full",
                    "regrouped" => "waiting for a spot check: part of it was checked before",
                    _ => "picked and waiting for a spot check: in the sample",
                }
                .into(),
            });
        }
    }
    out
}

const NOT_OPEN: &str =
    "Titles are withheld: the repository is not confirmed public and sharing private items is off.";
const NESTED: &str = "Titles are withheld: this folder is part of a larger repository, whose history these are, and sharing private items is off.";
const OTHER_REPO: &str = "Titles are withheld: the record holds reads of a different repository address than this folder has now.";

/// Why titles must be left out although the caller's check of the project may say they are open.
pub(crate) fn withheld(
    data_dir: &Path,
    project: &Project,
    log: &Log,
    text_open: bool,
) -> Option<&'static str> {
    if !text_open {
        return Some(NOT_OPEN);
    }
    let root = Path::new(&project.path);
    if record::inside_another_repo(project) && !crate::exposure::share_enabled(Some(data_dir), root)
    {
        return Some(NESTED);
    }
    // the record is named by the folder, where another repository can be put later
    let now = crate::landed::slug_of(project);
    log.events
        .iter()
        .filter(|e| e.kind == "read")
        .filter_map(|e| e.data["repo"].as_str())
        .any(|r| !now.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(r)))
        .then_some(OTHER_REPO)
}

/// The parts of the range that no read covered.
pub(crate) fn gaps(log: &Log, range: &Range, now: i64) -> Vec<String> {
    let spans = record::coverage(log, false, now);
    let end = range.to_secs.map_or(now, |t| t.min(now));
    let start = range.from_secs.unwrap_or(i64::MIN);
    let mut out = Vec::new();
    if start >= end {
        return out;
    }
    let Some(first) = spans.first() else {
        out.push("No read of this project's history is in the record, so no part of the range is covered.".into());
        return out;
    };
    if start < first.from {
        out.push(format!(
            "History older than the record: nothing before {} was read.",
            iso_utc(first.from.min(end))
        ));
    }
    for pair in spans.windows(2) {
        let (a, b) = (pair[0].to.max(start), pair[1].from.min(end));
        if a < b {
            out.push(format!("Never read: {} to {}.", iso_utc(a), iso_utc(b)));
        }
    }
    let last = spans.iter().map(|s| s.to).max().unwrap_or(first.to);
    if last < end {
        out.push(format!(
            "Not covered: {} to {}, after the last recorded read. A later read on the same day that found nothing new is not recorded.",
            iso_utc(last.max(start)),
            iso_utc(end)
        ));
    }
    out
}

/// The facts of one change that the record does not know.
pub(crate) fn not_checked(c: &Change) -> Vec<&'static str> {
    let f = &c.facts;
    let mut out = Vec::new();
    if f.how.kind == "unknown" {
        out.push("how it landed");
    }
    if f.checks == "unknown" {
        out.push("checks");
    }
    if f.after_open.is_some() {
        out.push("checks on the merged commit");
    }
    if f.review_people == "unknown" || f.review_bots == "unknown" {
        out.push("reviews");
    }
    match &f.files {
        None => out.push("changed files"),
        Some(x) if x.state != "checked" => out.push("some changed files"),
        _ => {}
    }
    if f.items.is_empty() && !matches!(f.how.kind.as_str(), "pull" | "direct") {
        out.push("linked items");
    }
    out
}

pub(crate) fn how(kind: &str, number: Option<u64>, base: Option<&str>) -> String {
    let n = number.map(|n| format!(" #{n}")).unwrap_or_default();
    match kind {
        "pull" => format!("pull request{n}"),
        "direct" => "straight to the default branch".into(),
        "otherBranch" => format!(
            "pull request{n} into {}, then on without one",
            base.unwrap_or("another branch")
        ),
        _ => "not checked".into(),
    }
}

pub(crate) fn how_of(c: &Change) -> String {
    let h = &c.facts.how;
    how(&h.kind, h.number.map(u64::from), h.base.as_deref())
}

fn check_words(state: &str) -> &str {
    match state {
        "cancelled" => "cancelled (not passed)",
        "none" => "no checks ran",
        "unknown" => "not checked",
        "pending" => "not finished",
        other => other,
    }
}

fn checks_of(c: &Change) -> String {
    let mut s = check_words(&c.facts.checks).to_string();
    if c.facts.failed_after_merge == Some(true) {
        s.push_str("; a check failed on the merged commit");
    }
    if c.facts.cancelled_after_merge == Some(true) {
        s.push_str("; checks on the merged commit were cancelled");
    }
    s
}

fn review_words(state: &str) -> &str {
    match state {
        "changesRequested" => "changes requested",
        "commented" => "commented, not approved",
        "none" => "no review",
        "unknown" => "not checked",
        other => other,
    }
}

fn items_of(c: &Change) -> String {
    c.facts
        .items
        .iter()
        .map(|i| i.id.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn agents_of(c: &Change) -> String {
    let mut names: Vec<&str> = c.facts.agents.iter().map(|a| a.agent.as_str()).collect();
    names.dedup();
    if names.is_empty() {
        "unknown".into()
    } else {
        names.join(" ")
    }
}

pub(crate) fn flags_of(c: &Change) -> String {
    let mut out: Vec<String> = c
        .attention
        .iter()
        .filter(|a| **a != "riskyFiles")
        .map(|a| spot_flag_words(a).to_string())
        .collect();
    if let Some(f) = &c.facts.files {
        out.extend(f.flags.iter().map(|(kind, n)| format!("{kind} x{n}")));
    }
    out.join("; ")
}

fn field_words(field: &str) -> &str {
    match field {
        "how" => "how it landed",
        "when" => "landed at",
        "mergedBy" => "merged by",
        "failedAfterMerge" => "failed on the merged commit",
        "cancelledAfterMerge" => "cancelled on the merged commit",
        "afterOpen" => "checks on the merged commit",
        "reviewPeople" => "people's review",
        "reviewBots" => "bot review",
        "items" => "linked items",
        "agents" => "agent signs",
        "models" => "models named",
        "runs" => "sessions named",
        "files" => "changed files",
        "also" => "other commits",
        "partOf" => "part of",
        other => other,
    }
}

fn merged_by_words(state: &str) -> &'static str {
    match state {
        "same" => "the opener",
        "another" => "another account",
        "notApplicable" => "no pull request",
        _ => "not checked",
    }
}

/// The value of one corrected field in words.
fn value_words(field: &str, v: &Value) -> String {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let list = |name: fn(&Value) -> &Value| {
        let all: Vec<String> = v
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| text(name(x)))
            .collect();
        if all.is_empty() {
            "none".to_string()
        } else {
            all.join(" ")
        }
    };
    let said = match (field, v) {
        ("afterOpen", Value::Null) => "nothing outstanding".into(),
        (_, Value::Null) => "not known".into(),
        ("how", _) => how(
            v["kind"].as_str().unwrap_or_default(),
            v["number"].as_u64(),
            v["base"].as_str(),
        ),
        ("checks" | "afterOpen", _) => check_words(&text(v)).to_string(),
        ("reviewPeople" | "reviewBots", _) => review_words(&text(v)).to_string(),
        ("mergedBy", _) => merged_by_words(&text(v)).to_string(),
        ("when", _) => v.as_i64().map(iso_utc).unwrap_or_default(),
        ("items", _) => list(|x| &x["id"]),
        ("agents", _) => list(|x| &x["agent"]),
        ("also" | "models" | "runs", _) => list(|x| x),
        ("files", _) => {
            let mut words = vec![text(&v["state"])];
            for (kind, n) in v["flags"].as_object().into_iter().flatten() {
                words.push(format!("{kind} x{n}"));
            }
            words.join(", ")
        }
        (_, Value::Bool(b)) => if *b { "yes" } else { "no" }.into(),
        (_, Value::String(s)) => s.clone(),
        (_, other) => other.to_string(),
    };
    crate::pull_view::shown(&said)
}

/// One corrected field in words. `redact` leaves titles out of the old and new values too.
fn correction_words(field: &str, value: &Value, redact: bool) -> String {
    let say = |v: &Value| {
        if redact && field == "title" {
            WITHHELD.to_string()
        } else {
            value_words(field, v)
        }
    };
    format!(
        "{}: {} -> {}",
        field_words(field),
        say(&value["old"]),
        say(&value["new"])
    )
}

fn corrections_of(c: &Correction, redact: bool) -> String {
    c.changes
        .iter()
        .map(|(field, v)| correction_words(field, v, redact))
        .collect::<Vec<_>>()
        .join("; ")
}

fn when_of(c: &Change) -> String {
    c.facts
        .when
        .map(iso_utc)
        .unwrap_or_else(|| format!("not known (recorded {})", c.recorded_at))
}

fn approval_words(a: &Approval) -> (String, String) {
    let items: Vec<String> = a
        .items
        .iter()
        .map(|i| format!("{} ({})", i.id, i.hash))
        .collect();
    let l = &a.limits;
    let mut limits = Vec::new();
    for (name, v) in [
        ("minutes per item", l.per_item_minutes.map(u64::from)),
        ("minutes per run", l.run_minutes.map(u64::from)),
        ("tokens per item", l.per_item_tokens),
        ("tokens per run", l.run_tokens),
    ] {
        if let Some(v) = v {
            limits.push(format!("{v} {name}"));
        }
    }
    let mut detail = format!(
        "run {}; {} held back; limits: {}",
        a.run_id,
        a.held,
        if limits.is_empty() {
            "none".to_string()
        } else {
            limits.join(", ")
        }
    );
    if a.imported {
        detail.push_str("; imported from an earlier run record");
    }
    (items.join(" "), detail)
}

fn damaged_words(log: &Log) -> Vec<String> {
    let mut out: Vec<String> = log
        .damaged
        .iter()
        .take(200)
        .map(|n| format!("Line {n} of the record is damaged and could not be read."))
        .collect();
    if log.damaged.len() > 200 {
        out.push(format!(
            "{} more damaged lines are not listed.",
            log.damaged.len() - 200
        ));
    }
    if log.unknown > 0 {
        out.push(format!(
            "{} lines are of a kind this version of the app does not know; they are kept in the record and not shown here.",
            log.unknown
        ));
    }
    if log.truncated {
        out.push("The record is larger than the app reads: everything after the limit is missing from this file.".into());
    }
    out
}

pub(crate) fn md(s: &str) -> String {
    md_cell(&s.replace('\\', "\\\\"))
        .replace('<', "&lt;")
        .replace('[', "\\[")
        .replace('`', "\\`")
}

fn markdown(r: &Report) -> String {
    let mut o = format!(
        "# Audit record: {}\n\n> **{NOT_ENCRYPTED}**\n\n{WHAT_IT_IS}\n\n- Range: {}\n- Generated: {}\n- App version: {}\n",
        md(r.project),
        md(&r.range),
        r.generated,
        r.version
    );
    if let Some(why) = r.withheld {
        o.push_str(&format!("- {why}\n"));
    }
    let list = |o: &mut String, title: &str, lines: &[String], none: &str| {
        o.push_str(&format!("\n## {title}\n\n"));
        if lines.is_empty() {
            o.push_str(&format!("{none}\n"));
        }
        for l in lines {
            o.push_str(&format!("- {}\n", md(l)));
        }
    };
    list(
        &mut o,
        "Gaps",
        &r.gaps,
        "No period in the range is known to be unread. This does not show that the record is complete.",
    );
    o.push_str(&format!("\n## Landed changes ({})\n\n", r.changes.len()));
    if r.changes.is_empty() {
        o.push_str("None recorded in the range.\n");
    } else {
        o.push_str("| Landed (UTC) | Commit | How | Title | Checks | People's review | Bot review | Merged by | Linked items | Agent signs | Flags |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    }
    for c in &r.changes {
        let cells = [
            when_of(c),
            c.facts.sha.chars().take(12).collect(),
            how_of(c),
            c.facts.title.clone(),
            checks_of(c),
            review_words(&c.facts.review_people).to_string(),
            review_words(&c.facts.review_bots).to_string(),
            merged_by_words(&c.facts.merged_by).to_string(),
            items_of(c),
            agents_of(c),
            flags_of(c),
        ];
        let cells: Vec<String> = cells.iter().map(|s| md(s)).collect();
        o.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    let corrections: Vec<String> = r
        .changes
        .iter()
        .chain(&r.grouped)
        .flat_map(|c| {
            c.corrections.iter().map(move |x| {
                format!(
                    "{} commit {}: {}",
                    x.at,
                    c.facts.sha.chars().take(12).collect::<String>(),
                    corrections_of(x, r.withheld.is_some())
                )
            })
        })
        .collect();
    list(&mut o, "Corrections", &corrections, "None recorded.");
    let approvals: Vec<String> = r
        .approvals
        .iter()
        .map(|a| {
            let (items, detail) = approval_words(a);
            format!("{} approved: {items}; {detail}", a.approved_at)
        })
        .collect();
    list(
        &mut o,
        "Run approvals",
        &approvals,
        "None recorded in the range.",
    );
    let sessions: Vec<String> = r
        .sessions
        .iter()
        .map(|(at, commit, detail)| {
            let from = commit.chars().take(12).collect::<String>();
            let from = if from.is_empty() { "not known" } else { &from };
            format!("{at} from commit {from}: {detail}")
        })
        .collect();
    list(
        &mut o,
        "Sessions started from the app",
        &sessions,
        "None recorded in the range.",
    );
    if !sessions.is_empty() {
        o.push_str(&format!("\n{WHAT_A_SESSION_IS}\n"));
    }
    let spot_checks: Vec<String> = r
        .spot_checks
        .iter()
        .map(|s| {
            let commit: String = s.sha.chars().take(12).collect();
            let commit = if commit.is_empty() {
                commit
            } else {
                format!("commit {commit}: ")
            };
            format!("{} {commit}{}", s.at, s.detail).trim().to_string()
        })
        .collect();
    list(
        &mut o,
        "Spot checks",
        &spot_checks,
        "Spot checks were never switched on for this project.",
    );
    if !spot_checks.is_empty() {
        o.push_str(&format!("\n{WHAT_A_PASS_IS}\n"));
    }
    let guardrails: Vec<String> = r
        .guardrails
        .iter()
        .map(|(at, detail)| format!("{at} {detail}"))
        .collect();
    list(
        &mut o,
        "Guardrails",
        &guardrails,
        "No answer about the protection on GitHub was recorded.",
    );
    if !guardrails.is_empty() {
        o.push_str("\nAn answer is recorded when it is first known and when it changes, not each time it is read.\n");
    }
    let survey: Vec<String> = r
        .survey
        .iter()
        .map(|(at, detail)| format!("{at} {detail}"))
        .collect();
    list(
        &mut o,
        "Answers about the project",
        &survey,
        "No question was answered and nothing was set aside in this range.",
    );
    let created: Vec<String> = r
        .created
        .iter()
        .map(|(at, detail)| format!("{at} {detail}"))
        .collect();
    list(
        &mut o,
        "Files the app created",
        &created,
        "The app created no file of the project in this range.",
    );
    let edits: Vec<String> = r
        .edits
        .iter()
        .map(|(at, detail)| format!("{at} {detail}"))
        .collect();
    list(
        &mut o,
        "Items changed in the app",
        &edits,
        "No item was changed or added from the app in this range.",
    );
    list(
        &mut o,
        "Damaged or unread lines",
        &damaged_words(r.log),
        "None.",
    );
    let mut by_what: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (sha, what) in &r.unchecked {
        by_what.entry(what).or_default().push(sha);
    }
    let unchecked: Vec<String> = by_what
        .iter()
        .map(|(what, shas)| format!("{what}, {} commits: {}", shas.len(), shas.join(" ")))
        .collect();
    list(
        &mut o,
        "Facts not checked",
        &unchecked,
        "None among the changes listed.",
    );
    o
}

fn csv(r: &Report) -> String {
    let mut o = String::from(
        "record,time_utc,commit,how,title,checks,people_review,bot_review,merged_by,linked_items,agent_signs,flags,detail\n",
    );
    let mut line = |cells: [&str; 13]| {
        o.push_str(&cells.map(csv_cell).join(","));
        o.push('\n');
    };
    let note =
        |line: &mut dyn FnMut([&str; 13]), kind: &str, time: &str, sha: &str, detail: &str| {
            line([kind, time, sha, "", "", "", "", "", "", "", "", "", detail]);
        };
    note(&mut line, "about", &r.generated, "", WHAT_IT_IS);
    note(&mut line, "about", "", "", NOT_ENCRYPTED);
    note(
        &mut line,
        "about",
        "",
        "",
        &format!("Project: {}", r.project),
    );
    note(&mut line, "about", "", "", &format!("Range: {}", r.range));
    note(
        &mut line,
        "about",
        "",
        "",
        &format!("App version: {}", r.version),
    );
    if let Some(why) = r.withheld {
        note(&mut line, "about", "", "", why);
    }
    for g in &r.gaps {
        note(&mut line, "gap", "", "", g);
    }
    for c in &r.changes {
        line([
            "change",
            &when_of(c),
            &c.facts.sha,
            &how_of(c),
            &c.facts.title,
            &checks_of(c),
            review_words(&c.facts.review_people),
            review_words(&c.facts.review_bots),
            merged_by_words(&c.facts.merged_by),
            &items_of(c),
            &agents_of(c),
            &flags_of(c),
            &format!("first recorded {}", c.recorded_at),
        ]);
    }
    for c in r.changes.iter().chain(&r.grouped) {
        for x in &c.corrections {
            note(
                &mut line,
                "correction",
                &x.at,
                &c.facts.sha,
                &corrections_of(x, r.withheld.is_some()),
            );
        }
    }
    for a in &r.approvals {
        let (items, detail) = approval_words(a);
        line([
            "approval",
            &a.approved_at,
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &items,
            "",
            "",
            &detail,
        ]);
    }
    if !r.sessions.is_empty() {
        note(&mut line, "about", "", "", WHAT_A_SESSION_IS);
    }
    for (at, commit, detail) in &r.sessions {
        note(&mut line, "session", at, commit, detail);
    }
    if !r.spot_checks.is_empty() {
        note(&mut line, "about", "", "", WHAT_A_PASS_IS);
    }
    for (at, detail) in &r.guardrails {
        note(&mut line, "guardrails", at, "", detail);
    }
    for (at, detail) in &r.survey {
        note(&mut line, "answer", at, "", detail);
    }
    for (at, detail) in &r.created {
        note(&mut line, "created", at, "", detail);
    }
    for (at, detail) in &r.edits {
        note(&mut line, "item", at, "", detail);
    }
    for s in &r.spot_checks {
        note(&mut line, "spot-check", &s.at, &s.sha, &s.detail);
    }
    for d in damaged_words(r.log) {
        note(&mut line, "damaged", "", "", &d);
    }
    for (sha, what) in &r.unchecked {
        note(&mut line, "not-checked", "", sha, what);
    }
    o
}

pub fn audit_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("audit-exports")
}

/// Write a new file into `dir`, kept as the record is: the owner's alone, and no link followed. Never overwrites.
pub(crate) fn write_new(
    dir: &Path,
    stem: &str,
    format: Format,
    body: &str,
) -> Result<String, String> {
    let name = (1..100)
        .map(|n| match n {
            1 => format!("{stem}.{}", format.ext()),
            n => format!("{stem}-{n}.{}", format.ext()),
        })
        .find(|name| !dir.join(name).exists())
        .ok_or("too many exports at once")?;
    record::make_dir(dir)?;
    let path = dir.join(name);
    record::open(&path, OpenOptions::new().write(true).create_new(true))?
        .write_all(body.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let path = path.to_string_lossy();
    Ok(path.strip_prefix(r"\\?\").unwrap_or(&path).to_string())
}

/// Write the audit record of `project` for `range` and return where it went. `text_open` is what
/// [`crate::share::root_text_open`] says now; when false, titles are withheld.
#[allow(clippy::too_many_arguments)] // one flat argument per input the report is built from
pub fn export(
    data_dir: &Path,
    project: &Project,
    format: Format,
    range: &Range,
    text_open: bool,
    version: &str,
    now: i64,
) -> Result<Exported, String> {
    range.validate()?;
    let (_, log, warning) = record::open_record(data_dir, project, now)?;
    let (mut changes, mut approvals) = record::entries(&log);
    changes.retain(|c| range.holds(c.time()));
    changes.sort_by_key(|c| std::cmp::Reverse(c.time()));
    let withheld = withheld(data_dir, project, &log, text_open);
    if withheld.is_some() {
        for c in &mut changes {
            c.facts.title = WITHHELD.to_string();
        }
    }
    let (grouped, changes): (Vec<Change>, Vec<Change>) =
        changes.into_iter().partition(|c| c.facts.part_of.is_some());
    approvals.retain(|a| range.holds(parse_iso(&a.approved_at).unwrap_or(0)));
    approvals.sort_by(|a, b| b.approved_at.cmp(&a.approved_at));
    let mut gaps = gaps(&log, range, now);
    // the reason names a folder on this computer, so it stays out of the file
    if warning.is_some() {
        gaps.push(
            "Some run approvals may be missing: they could not be added to the record.".into(),
        );
    }
    let unchecked = changes
        .iter()
        .filter_map(|c| {
            let what = not_checked(c);
            (!what.is_empty()).then(|| {
                (
                    c.facts.sha.chars().take(12).collect(),
                    format!("{} not checked", what.join(", ")),
                )
            })
        })
        .collect();
    let report = Report {
        project: &project.name,
        version,
        generated: iso_utc(now),
        range: range.words(),
        spot_checks: spot_lines(&log, &changes, &grouped, withheld.is_some()),
        sessions: launches::lines(&log, &|at| range.holds(at)),
        survey: survey::lines(
            &log,
            &|at| range.holds(parse_iso(at).unwrap_or(0)),
            withheld.is_some(),
            crate::landed::slug_of(project).as_deref(),
        ),
        created: project_draft::lines(&log, &|at| range.holds(parse_iso(at).unwrap_or(0))),
        edits: edit_items::lines(
            &log,
            &|at| range.holds(parse_iso(at).unwrap_or(0)),
            withheld.is_some(),
        ),
        guardrails: guardrails::lines(&log, &|at| range.side(parse_iso(at).unwrap_or(0))),
        changes,
        grouped,
        approvals,
        gaps,
        unchecked,
        log: &log,
        withheld,
    };
    let body = match format {
        Format::Markdown => markdown(&report),
        Format::Csv => csv(&report),
    };
    let stem = format!("{}-audit-{now}", export::slug(&project.name));
    let path = write_new(&audit_dir(data_dir), &stem, format, &body)?;
    Ok(Exported {
        path,
        changes: report.changes.len() as u32,
        approvals: report.approvals.len() as u32,
        gaps: report.gaps.len() as u32,
        damaged: log.damaged.len() as u32,
        redacted: report.withheld.is_some(),
    })
}
