//! The log of decisions and risks a project keeps in Markdown: when, what was asked or feared, what was decided or is done about
//! it, by whom, and whether it is still open. Closed rows are kept: they are the point of a log.
//!
//! The shape is generic: a table is read by what its columns are called, and a list row by its checkbox and the words
//! "decided by … on …". What is not written down is `None`, never a guess. The work items of a project do not come from here:
//! `scan` reads those as before.

use crate::manifest::TrackerKind;
use crate::parse::{any, clean, is_separator, norm, row_id, split_row, status_state};
use crate::State;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The most rows kept for one project.
pub const MAX_ENTRIES: usize = 500;

/// Files read by their name when the manifest does not list them.
pub const NAMED: [(&str, TrackerKind); 4] = [
    ("DECISIONS.md", TrackerKind::Decisions),
    ("docs/DECISIONS.md", TrackerKind::Decisions),
    ("RISKS.md", TrackerKind::Risks),
    ("docs/RISKS.md", TrackerKind::Risks),
];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogKind {
    Decision,
    Risk,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogState {
    Open,
    Closed,
    /// Dropped or replaced by a later one.
    Withdrawn,
}

/// One row of the log. The texts are as private as an item's text.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub kind: LogKind,
    pub state: LogState,
    /// `YYYY-MM-DD` as written in the row.
    pub date: Option<String>,
    /// The question or the risk.
    pub text: String,
    /// The answer or the mitigation.
    pub answer: Option<String>,
    /// Who decided, or who looks after the risk.
    pub by: Option<String>,
    /// The id of the row itself.
    pub row_id: Option<String>,
    /// Ids of work items the row names in a column for them.
    pub items: Vec<String>,
    pub file: String,
    pub line: u32,
}

/// What a tracker of this kind logs, if it is a log.
pub fn kind_of(k: TrackerKind) -> Option<LogKind> {
    match k {
        TrackerKind::Decisions => Some(LogKind::Decision),
        TrackerKind::Risks => Some(LogKind::Risk),
        _ => None,
    }
}

fn date_in(s: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})\b").unwrap());
    let c = r.captures(s)?;
    let (m, d): (u32, u32) = (c[2].parse().ok()?, c[3].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| c[0].to_string())
}

/// A cell with something in it.
pub(crate) fn said(s: &str) -> Option<String> {
    let s = clean(s);
    (!matches!(s.as_str(), "" | "-" | "—" | "–" | "?" | "TBD" | "tbd")).then_some(s)
}

/// Every id in a cell, such as `Q1, Q2` or `#12`.
fn ids_in(s: &str) -> Vec<String> {
    clean(s)
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter_map(|w| {
            let pull = w.strip_prefix('#').is_some_and(|n| {
                !n.is_empty() && n.len() < 8 && n.bytes().all(|b| b.is_ascii_digit())
            });
            if pull {
                Some(w.to_string())
            } else {
                row_id(w)
            }
        })
        .take(10)
        .collect()
}

fn state_of(status: &str) -> LogState {
    let n = norm(status);
    let first = |words: &[&str]| words.iter().any(|w| n.starts_with(&format!(" {w} ")));
    if first(&[
        "withdrawn",
        "superseded",
        "dropped",
        "cancelled",
        "canceled",
        "obsolete",
        "replaced",
        "retired",
        "abandoned",
        "deprecated",
    ]) {
        LogState::Withdrawn
    } else if first(&[
        "decided",
        "accepted",
        "approved",
        "rejected",
        "declined",
        "closed",
        "resolved",
        "answered",
        "mitigated",
        "settled",
        "agreed",
    ]) || matches!(n.trim(), "yes" | "no")
        || status_state(status) == Some(State::Done)
    {
        LogState::Closed
    } else {
        LogState::Open
    }
}

/// Which column holds what, from the header of a table.
#[derive(Default)]
pub(crate) struct Columns {
    pub(crate) width: usize,
    id: Option<usize>,
    pub(crate) date: Option<usize>,
    text: Option<usize>,
    pub(crate) answer: Option<usize>,
    pub(crate) by: Option<usize>,
    pub(crate) status: Option<usize>,
    items: Option<usize>,
    /// The text is under "Decision" and there is no column for a question: what is written was decided.
    taken: bool,
}

impl Columns {
    /// `None` for a table that is not a log: it names neither a question, a decision nor a risk.
    pub(crate) fn of(header: &[String], kind: LogKind) -> Option<Columns> {
        let n: Vec<String> = header.iter().map(|c| norm(c)).collect();
        let is = |words: &[&str]| {
            n.iter()
                .position(|h| words.iter().any(|w| *h == format!(" {w} ")))
        };
        let answer = is(&[
            "answer",
            "outcome",
            "resolution",
            "choice",
            "mitigation",
            "response",
            "plan",
            "what we do",
            "decision taken",
        ]);
        // also "Decision, status and date"
        let decision = is(&["decision"]).or_else(|| n.iter().position(|h| any(h, &["decision"])));
        let asked = is(&[
            "question",
            "risk",
            "topic",
            "issue",
            "title",
            "description",
            "summary",
            "what",
        ]);
        // "Question | Decision" asks and answers; "Decision" alone is what was decided, or is still to be
        let (text, answer) = match (asked, decision, kind) {
            (Some(q), Some(d), LogKind::Decision) => (Some(q), answer.or(Some(d))),
            (q, d, LogKind::Decision) => (d.or(q), answer),
            (q, _, LogKind::Risk) => (q, answer),
        };
        text?;
        Some(Columns {
            width: header.len(),
            id: is(&["id", "no", "nr", "ref", "new id"])
                .or(header.iter().position(|c| c.trim() == "#")),
            date: is(&[
                "date",
                "when",
                "decided on",
                "decided",
                "raised",
                "raised on",
            ]),
            taken: kind == LogKind::Decision
                && asked.is_none()
                && answer.is_none()
                && !n.iter().any(|h| {
                    any(
                        h,
                        &[
                            "recommendation",
                            "recommended",
                            "proposal",
                            "proposed",
                            "options",
                        ],
                    )
                }),
            text,
            answer,
            by: is(&["by", "who", "owner", "decider", "decided by"]),
            status: is(&["status", "state"]),
            items: is(&[
                "item",
                "items",
                "linked item",
                "linked items",
                "work item",
                "ticket",
                "related",
            ]),
        })
    }

    fn row(&self, cells: &[String], kind: LogKind, file: &str, line: usize) -> Option<LogEntry> {
        // an unescaped `|` shifts what follows it, so a longer row is not taken apart by column
        if cells.len() > self.width {
            return None;
        }
        let cell = |ix: Option<usize>| ix.and_then(|i| cells.get(i)).and_then(|c| said(c));
        let text = cell(self.text)?;
        let answer = cell(self.answer);
        let state = match self.status {
            Some(ix) => state_of(cells.get(ix).map_or("", |c| c.as_str())),
            // no such column: a decision with its answer is taken; a risk stays until someone says it is gone
            None if kind == LogKind::Decision && (answer.is_some() || self.taken) => {
                LogState::Closed
            }
            None => LogState::Open,
        };
        Some(LogEntry {
            kind,
            state,
            // without a column for it, the date can stand beside the decision
            date: match self.date {
                Some(_) => cell(self.date).and_then(|d| date_in(&d)),
                None => answer.as_deref().and_then(date_in),
            },
            row_id: cell(self.id)
                .and_then(|c| row_id(&c))
                .or_else(|| row_id(&text)),
            text,
            answer,
            by: cell(self.by),
            items: cell(self.items).map(|c| ids_in(&c)).unwrap_or_default(),
            file: file.into(),
            line: line as u32,
        })
    }
}

/// "…, decided by the owner on 2026-12-15: yes" as question, decider, date and answer.
fn from_list(
    body: &str,
    mark: Option<char>,
    kind: LogKind,
    file: &str,
    line: usize,
) -> Option<LogEntry> {
    static BY: OnceLock<Regex> = OnceLock::new();
    static LEAD: OnceLock<Regex> = OnceLock::new();
    let by = BY.get_or_init(|| {
        Regex::new(r"(?i)[\s,;(.]*\b(?:decided|closed|accepted|mitigated)(?:\s+by\s+(.{1,60}?))?\s+on\s+(\d{4}-\d{2}-\d{2})\)?\s*(?:[:.,;]\s*(.*))?$").unwrap()
    });
    let lead = LEAD.get_or_init(|| {
        Regex::new(r"^(?:\*\*|__)?\(?(\d{4}-\d{2}-\d{2})\)?(?:[:.]?(?:\*\*|__))?\s*[:–—-]?\s+")
            .unwrap()
    });
    let mut body = body.trim();
    let mut date = None;
    if let Some(c) = lead.captures(body) {
        date = date_in(&c[1]);
        body = &body[c[0].len()..];
    }
    let (mut text, mut who, mut answer) = (body, None, None);
    // "to be decided on" names a day to come, not a decision
    let taken = by.captures(body).filter(|c| {
        let before = norm(&body[..c.get(0).unwrap().start()]);
        ![
            "to be",
            "will be",
            "not",
            "not yet",
            "never",
            "must be",
            "should be",
        ]
        .iter()
        .any(|w| before.ends_with(&format!(" {w} ")))
    });
    if let Some(c) = taken {
        text = &body[..c.get(0).unwrap().start()];
        who = c.get(1).and_then(|m| said(m.as_str()));
        date = date_in(&c[2]).or(date);
        answer = c.get(3).and_then(|m| said(m.as_str()));
    }
    let state = match mark {
        Some('x' | 'X') => LogState::Closed,
        Some('-') => LogState::Withdrawn,
        Some(_) => LogState::Open,
        None if text.len() < body.len() => LogState::Closed,
        // a line of a dated log says what was decided, unless it asks
        None if kind == LogKind::Decision && date.is_some() && !text.ends_with('?') => {
            LogState::Closed
        }
        None => LogState::Open,
    };
    let text = said(text)?;
    Some(LogEntry {
        kind,
        state,
        date,
        row_id: row_id(&text),
        text,
        answer,
        by: who,
        items: vec![],
        file: file.into(),
        line: line as u32,
    })
}

/// Every decision or risk in a log file.
pub fn parse(file: &str, text: &str, kind: LogKind) -> Vec<LogEntry> {
    static ROW: OnceLock<Regex> = OnceLock::new();
    static BOX: OnceLock<Regex> = OnceLock::new();
    let row = ROW.get_or_init(|| Regex::new(r"^ ?(?:[-*+]|\d+[.)])\s+(.*\S)\s*$").unwrap());
    let tick = BOX.get_or_init(|| Regex::new(r"^\[([ xX~/\-])\]\s+(.*\S)$").unwrap());
    let mut out: Vec<LogEntry> = vec![];
    // the columns of the table being read; `Some(None)` is a table that is no log
    let mut table: Option<Option<Columns>> = None;
    let (mut in_code, mut in_comment) = (false, false);
    for (i, line) in text.lines().enumerate() {
        if out.len() >= MAX_ENTRIES {
            break;
        }
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if t.starts_with("<!--") {
            in_comment = true;
        }
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if in_code {
            continue;
        }
        if t.starts_with('|') {
            // `\|` is a pipe in the text, not the end of a cell
            let cells: Vec<String> = split_row(&line.replace("\\|", "\u{1}"))
                .into_iter()
                .map(|c| c.replace('\u{1}', "|"))
                .collect();
            match &table {
                None => table = Some(Columns::of(&cells, kind)),
                Some(_) if is_separator(&cells) => {}
                Some(None) => {}
                Some(Some(c)) => out.extend(c.row(&cells, kind, file, i + 1)),
            }
            continue;
        }
        table = None;
        let Some(c) = row.captures(line) else {
            continue;
        };
        let (mark, body) = match tick.captures(&c[1]) {
            Some(b) => (b[1].chars().next(), b[2].to_string()),
            None => (None, c[1].to_string()),
        };
        // a plain bullet explains the decision above it; a row of a list has a box, a date or "decided on"
        let entry = from_list(&body, mark, kind, file, i + 1);
        out.extend(entry.filter(|e| mark.is_some() || e.date.is_some()));
    }
    out
}

#[cfg(test)]
#[path = "decisions_tests.rs"]
mod tests;
