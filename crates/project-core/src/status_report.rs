//! "Export status report": where a project or a group stands, as dated Markdown in the exports folder. Made only from what the
//! app already read and the saved record: it reads no repository and asks GitHub nothing about the work.
//!
//! Every section says which time it is about and what it does not know. Text of a repository that is not open is withheld by
//! the rule of every export ([`crate::share`]); money is in it only when the caller switched it on.

use crate::audit::{self, Range};
use crate::decisions::{LogEntry, LogKind, LogState};
use crate::export::{self, Format};
use crate::handoff::iso_utc;
use crate::model::{Item, Kind, Project, State};
use crate::queue;
use crate::record::{self, Change};
use crate::scan::{MAX_ISSUES, MAX_PRS};
use crate::share::{self, WITHHELD};
use crate::spot;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Said in every report.
pub const WHAT_IT_IS: &str = "This report lists what this computer has read from the projects' own files and from GitHub. It does not judge the quality of the work and it does not predict when anything will be finished. Something that is not listed may still have happened.";
const NO_RUN_LOGS: &str =
    "Run logs and the background runner's jobs were not read for this report.";
/// The most rows of one list for one project; the report says how many it leaves out.
const MOST: usize = 50;

/// Money for the whole report, as the app shows it for the group.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Money {
    /// `None`: not known.
    pub spend: Option<f64>,
    pub budget: Option<f64>,
    /// How many projects are counted in `spend`.
    pub projects: u32,
}

/// One project of the report.
pub struct Member {
    pub project: Project,
    /// What [`crate::share`] says now about the text of its repository.
    pub text_open: bool,
}

/// What the report is asked for.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    /// The group's name; `None` for a single project.
    pub group: Option<String>,
    pub range: Range,
    /// Projects of the group that were not found in the scan.
    #[serde(default)]
    pub missing: u32,
    /// Only when the owner switched amounts on for this report.
    #[serde(default)]
    pub money: Option<Money>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reported {
    pub path: String,
    pub projects: u32,
    /// Projects whose text was left out.
    pub withheld: u32,
}

/// Lines of one section of one project: what it is about, what is missing, then the rows.
struct Part {
    period: String,
    gaps: Vec<String>,
    rows: Vec<String>,
    none: &'static str,
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn part(o: &mut String, title: &str, p: Part) {
    o.push_str(&format!("\n### {title}\n\n{}\n", audit::md(&p.period)));
    for g in &p.gaps {
        o.push_str(&format!("\n**Gap:** {}\n", audit::md(g)));
    }
    o.push('\n');
    if p.rows.is_empty() {
        o.push_str(&format!("{}\n", p.none));
    }
    for r in p.rows.iter().take(MOST) {
        o.push_str(&format!("- {}\n", audit::md(r)));
    }
    if p.rows.len() > MOST {
        o.push_str(&format!("- and {} more, not listed\n", p.rows.len() - MOST));
    }
}

/// A row by its id and place, with its text when that is open.
fn item(i: &Item) -> String {
    let id = i.row_id.as_deref().filter(|id| !i.title().starts_with(id));
    let id = id.map(|id| format!("{id}: ")).unwrap_or_default();
    format!("{id}{} ({}:{})", i.title(), i.file, i.line)
}

fn entry(e: &LogEntry) -> String {
    let mut s = String::new();
    if let Some(id) = &e.row_id {
        s.push_str(&format!("{id}: "));
    }
    s.push_str(&e.text);
    if let Some(a) = &e.answer {
        s.push_str(&format!("; answer: {a}"));
    }
    if let Some(by) = &e.by {
        s.push_str(&format!("; by: {by}"));
    }
    if let Some(d) = &e.date {
        s.push_str(&format!("; {d}"));
    }
    format!("{s} ({}:{})", e.file, e.line)
}

/// Why the last scan may not hold every row.
fn scan_gaps(p: &Project) -> Vec<String> {
    let mut g = Vec::new();
    if p.no_tracker {
        g.push("No roadmap or task file was found, so progress is unknown.".into());
    }
    if p.items.iter().any(|i| i.kind == Kind::Issue) {
        g.push(format!(
            "Only the newest {MAX_ISSUES} GitHub issues are read; there may be more."
        ));
    }
    if p.remote_only {
        g.push(
            "The repository is not checked out: only some of its files were read, through GitHub."
                .into(),
        );
    }
    g
}

/// What is known about its pull requests, when that is not everything.
fn pull_gap(p: &Project) -> Option<String> {
    Some(match p.gh.as_str() {
        "ok" if p.prs.len() >= MAX_PRS => {
            format!("Only {MAX_PRS} open pull requests are read; there may be more.")
        }
        "ok" | "no-remote" => return None,
        "off" => "Open pull requests were not read: GitHub lookups are off.".into(),
        "unread" => "Open pull requests were not read yet.".into(),
        "remote" => "Open pull requests are not read for a repository that is not checked out.".into(),
        _ if p.prs.is_empty() => "Open pull requests could not be read.".into(),
        _ => "Open pull requests could not be read the last time. Those listed are from an earlier read and may be closed by now.".into(),
    })
}

/// The day a row was written for, against the days asked for. A row without a date is of no period.
fn in_days(e: &LogEntry, r: &Range) -> bool {
    e.date.as_deref().is_some_and(|d| {
        r.from_day.as_deref().is_none_or(|f| d >= f) && r.to_day.as_deref().is_none_or(|t| d <= t)
    })
}

fn log_parts(o: &mut String, p: &Project, kind: LogKind, range: &Range, now_words: &str) {
    let all: Vec<&LogEntry> = p.log.iter().filter(|e| e.kind == kind).collect();
    let open = all.iter().filter(|e| e.state == LogState::Open);
    let mut rows: Vec<String> = open.map(|e| format!("open: {}", entry(e))).collect();
    let shut = all.iter().filter(|e| e.state != LogState::Open);
    let (dated, undated): (Vec<&&LogEntry>, Vec<_>) = shut.partition(|e| e.date.is_some());
    for e in dated.into_iter().filter(|e| in_days(e, range)) {
        let word = match (e.state, kind) {
            (LogState::Withdrawn, _) => "withdrawn",
            (_, LogKind::Decision) => "decided",
            (_, LogKind::Risk) => "closed",
        };
        rows.push(format!("{word}: {}", entry(e)));
    }
    let mut gaps = Vec::new();
    if !undated.is_empty() {
        gaps.push(format!(
            "{} no date and not listed: whether it belongs to the period is not known.",
            count(undated.len(), "closed row has", "closed rows have")
        ));
    }
    if p.log.len() >= crate::decisions::MAX_ENTRIES {
        gaps.push(format!(
            "Only {} rows of the decision and risk files together are read; there may be more.",
            crate::decisions::MAX_ENTRIES
        ));
    }
    if p.remote_only {
        gaps.push("The repository is not checked out: only decision and risk files that its project file lists were read.".into());
    }
    if kind == LogKind::Decision {
        gaps.push(NO_RUN_LOGS.into());
    }
    let (title, none) = match kind {
        LogKind::Decision => (
            "Decisions",
            "None found in the project's decision files. Decisions kept elsewhere are not known.",
        ),
        LogKind::Risk => (
            "Risks",
            "None found in the project's risk files. That does not mean there are none.",
        ),
    };
    part(
        o,
        title,
        Part {
            period: format!("Open rows {now_words}, and closed rows dated in the period."),
            gaps,
            rows,
            none,
        },
    );
}

fn landed_words(c: &Change) -> String {
    let when = c
        .facts
        .when
        .map_or_else(|| "time not known".into(), iso_utc);
    let sha: String = c.facts.sha.chars().take(12).collect();
    let mut s = format!("{when} {sha} {}; {}", c.facts.title, audit::how_of(c));
    let flags = audit::flags_of(c);
    if !flags.is_empty() {
        s.push_str(&format!("; needs a look: {flags}"));
    }
    let unknown = audit::not_checked(c);
    if !unknown.is_empty() {
        s.push_str(&format!("; not checked: {}", unknown.join(", ")));
    }
    s
}

/// What landed and how spot checks went, from the saved record.
fn record_parts(o: &mut String, data_dir: &Path, m: &Member, range: &Range, now: i64) {
    let period = format!("Period: {}.", range.words());
    let log = match record::log_of(data_dir, &m.project) {
        Ok(log) => log,
        Err(_) => {
            // the reason names a folder on this computer
            for title in ["Landed", "Spot checks"] {
                part(
                    o,
                    title,
                    Part {
                        period: period.clone(),
                        gaps: vec!["The saved record could not be read.".into()],
                        rows: vec![],
                        none: "Not known.",
                    },
                );
            }
            return;
        }
    };
    let mut gaps = audit::gaps(&log, range, now);
    if !log.damaged.is_empty() || log.truncated {
        gaps.push("Part of the saved record is damaged or too long and was not read.".into());
    }
    let shut = audit::withheld(data_dir, &m.project, &log, m.text_open);
    let mut changes = record::entries(&log).0;
    changes.retain(|c| c.facts.part_of.is_none() && range.holds(c.time()));
    changes.sort_by_key(|c| std::cmp::Reverse(c.time()));
    let mut landed_gaps = gaps.clone();
    if let Some(why) = shut {
        landed_gaps.push(why.into());
        for c in &mut changes {
            c.facts.title = WITHHELD.to_string();
        }
    }
    part(
        o,
        "Landed",
        Part {
            period: format!(
                "{period} {} in the saved record.",
                count(changes.len(), "change", "changes")
            ),
            gaps: landed_gaps,
            rows: changes.iter().map(landed_words).collect(),
            none: "None recorded in the period.",
        },
    );
    let settings = spot::settings(&log);
    let on = settings.last().is_some_and(|(_, s)| s.on);
    let picks: Vec<_> = spot::picks(&log, None).0;
    let picks: Vec<_> = picks
        .iter()
        .filter(|p| range.holds(p.change.time()))
        .collect();
    let last = |v: &str| {
        let said = |p: &&&spot::Pick| {
            !p.waiting
                && p.change
                    .verdicts
                    .last()
                    .is_some_and(|s| s.verdict.verdict == v)
        };
        picks.iter().filter(said).count()
    };
    let mut rows = Vec::new();
    if !settings.is_empty() {
        rows.push(format!("{} passed", last("pass")));
        rows.push(format!("{} failed", last("fail")));
        rows.push(format!(
            "{} waiting for a check",
            picks.iter().filter(|p| p.waiting).count()
        ));
    }
    if settings.is_empty() || !on {
        gaps.push("Spot checks are off now, so new changes are not picked.".into());
    }
    let picked = |c: &&Change| picks.iter().any(|p| p.change.facts.sha == c.facts.sha);
    let (sampled_out, before): (Vec<&Change>, Vec<&Change>) = changes
        .iter()
        .filter(|c| !picked(c))
        .partition(|c| spot::in_force(&settings, c.time()).is_some());
    if !sampled_out.is_empty() {
        gaps.push(format!(
            "{} not picked and not looked at.",
            count(sampled_out.len(), "change was", "changes were")
        ));
    }
    if !settings.is_empty() && !before.is_empty() {
        gaps.push(format!(
            "{} while spot checks were off and not picked.",
            count(before.len(), "change landed", "changes landed")
        ));
    }
    part(
        o,
        "Spot checks",
        Part {
            period: format!("Changes that landed in the period: {}. A pass says that someone using this computer looked, not that the change is right.", range.words()),
            gaps,
            rows,
            none: "Spot checks were never switched on for this project.",
        },
    );
}

fn project_part(
    o: &mut String,
    data_dir: &Path,
    m: &Member,
    others: &[Project],
    range: &Range,
    now: i64,
) {
    // rows held by another project of the report; worked out before texts are withheld
    let held = queue::cross_project_holds(&m.project, others);
    // what is said now about the repository decides, not what the last scan said
    let mut p = if m.text_open {
        let mut p = m.project.clone();
        p.items.iter_mut().for_each(|i| i.full_text = None);
        p
    } else {
        share::redact(&m.project)
    };
    for h in held {
        if !p.queue.on_hold.iter().any(|x| x.id == h.id) {
            p.queue.on_hold.push(h);
        }
    }
    // the reason can quote a row of another project, whose text may not be open
    for h in &mut p.queue.on_hold {
        if h.reason.starts_with("depends on ") {
            h.reason = "waits for an unfinished item it depends on".into();
        }
    }
    o.push_str(&format!("\n## {}\n", audit::md(&p.name)));
    if !m.text_open {
        o.push_str("\nTexts are withheld: the repository is not confirmed public and sharing its item text is off.\n");
    }
    let now_words = "as the app last read them, not as they were in the period";
    let read = p.last_commit_ts;
    let as_of = if read > 0 {
        format!(
            "Rows {now_words}. Newest commit the app saw: {}.",
            iso_utc(read)
        )
    } else {
        format!("Rows {now_words}.")
    };
    let c = &p.counts;
    let progress = if p.no_tracker || c.total() == 0 {
        vec![]
    } else {
        let mut v = vec![
            format!("{}% (a row in progress counts as half)", p.percent),
            format!(
                "{} done, {} in progress, {} not started, {} blocked",
                c.done, c.partial, c.todo, c.blocked
            ),
        ];
        for g in &p.goals.list {
            let cites = |i: &&Item| p.goals.cited.get(&i.id).is_some_and(|x| x.contains(&g.id));
            let (all, done) = p.items.iter().filter(cites).fold((0, 0), |(a, d), i| {
                (a + 1, d + usize::from(i.state == State::Done))
            });
            v.push(format!(
                "goal {}: {}; {done} done of {}; success check: {}",
                g.id,
                g.text,
                count(all, "item that names it", "items that name it"),
                g.check.as_deref().unwrap_or("not written down")
            ));
        }
        v
    };
    part(
        o,
        "Progress",
        Part {
            period: as_of.clone(),
            gaps: scan_gaps(&p),
            rows: progress,
            none: "Not known.",
        },
    );
    record_parts(o, data_dir, m, range, now);

    let mut doing: Vec<String> = p
        .items
        .iter()
        .filter(|i| i.state == State::Partial)
        .map(|i| format!("in progress: {}", item(i)))
        .collect();
    for pr in &p.prs {
        let title = if pr.title.is_empty() {
            WITHHELD
        } else {
            &pr.title
        };
        let draft = if pr.is_draft { " (draft)" } else { "" };
        doing.push(format!("open pull request {}{draft}: {title}", pr.number));
    }
    let mut gaps = scan_gaps(&p);
    gaps.extend(pull_gap(&p));
    gaps.push("Work that no file or pull request mentions is not known.".into());
    gaps.push(NO_RUN_LOGS.into());
    part(
        o,
        "Work in progress",
        Part {
            period: as_of.clone(),
            gaps,
            rows: doing,
            none: "None found.",
        },
    );
    let mut stuck_gaps = scan_gaps(&p);
    stuck_gaps.push(NO_RUN_LOGS.into());
    stuck_gaps.push(
        "A row that waits only for a project outside this report may not be listed as held.".into(),
    );
    let stuck: Vec<String> = p
        .items
        .iter()
        .filter(|i| i.state == State::Blocked)
        .map(|i| format!("blocked: {}", item(i)))
        .chain(p.queue.on_hold.iter().filter_map(|h| {
            let i = p.items.iter().find(|i| i.id == h.id)?;
            (i.state != State::Blocked).then(|| format!("held: {}; {}", item(i), h.reason))
        }))
        .collect();
    part(
        o,
        "Stuck or held",
        Part {
            period: as_of,
            gaps: stuck_gaps,
            rows: stuck,
            none: "None found.",
        },
    );
    log_parts(o, &p, LogKind::Decision, range, now_words);
    log_parts(o, &p, LogKind::Risk, range, now_words);
}

/// The report as Markdown.
pub fn render(
    data_dir: &Path,
    members: &[Member],
    asked: &Asked,
    version: &str,
    now: i64,
) -> String {
    let name = asked
        .group
        .as_deref()
        .or_else(|| members.first().map(|m| m.project.name.as_str()))
        .unwrap_or("project");
    let mut o = format!(
        "# Status report: {}\n\n> **{}**\n\n{WHAT_IT_IS}\n\n- Period: {}\n- Generated: {}\n- App version: {version}\n",
        audit::md(name),
        audit::NOT_ENCRYPTED,
        audit::md(&asked.range.words()),
        iso_utc(now),
    );
    if asked.group.is_some() {
        o.push_str(&format!(
            "- {}\n",
            count(members.len(), "project", "projects")
        ));
    }
    if asked.missing > 0 {
        o.push_str(&format!(
            "- **Gap:** {} not in this report: not found in the scan, not read yet or not readable\n",
            count(
                asked.missing as usize,
                "project of this group was",
                "projects of this group were"
            )
        ));
    }
    if let Some(m) = &asked.money {
        let usd = |v: Option<f64>| match v.filter(|v| v.is_finite()) {
            Some(v) => format!("${v:.2}"),
            None => "not known".into(),
        };
        o.push_str(&format!(
            "\n## Cost\n\nNot limited to the period, and not a full total. For each project the app adds up to three run logs, or takes the newest approved run when no run log has a cost, and adds the background runner's jobs. Amounts are as noted there or estimated, not from a bill.\n\n**Gap:** only {} with cost tracking on {} looked at. Older runs, and projects without a recorded cost, add nothing to the sum.\n\n- Spend: {}\n- Shared budget: {}\n",
            count(m.projects as usize, "project", "projects"),
            if m.projects == 1 { "is" } else { "are" },
            usd(m.spend),
            m.budget.map_or_else(|| "none set".into(), |b| usd(Some(b))),
        ));
    }
    let all: Vec<Project> = members.iter().map(|m| m.project.clone()).collect();
    for m in members {
        project_part(&mut o, data_dir, m, &all, &asked.range, now);
    }
    o
}

/// Write the report into the exports folder and say where it went.
pub fn export(
    data_dir: &Path,
    members: &[Member],
    asked: &Asked,
    version: &str,
    now: i64,
) -> Result<Reported, String> {
    asked.range.validate()?;
    if members.is_empty() {
        return Err("there is no project to report on".into());
    }
    let body = render(data_dir, members, asked, version, now);
    let name = asked.group.as_deref().unwrap_or(&members[0].project.name);
    let stem = format!("{}-status-{now}", export::slug(name));
    let path = audit::write_new(
        &export::exports_dir(data_dir),
        &stem,
        Format::Markdown,
        &body,
    )?;
    Ok(Reported {
        path,
        projects: members.len() as u32,
        withheld: members.iter().filter(|m| !m.text_open).count() as u32,
    })
}

#[cfg(test)]
#[path = "status_report_tests.rs"]
mod tests;
