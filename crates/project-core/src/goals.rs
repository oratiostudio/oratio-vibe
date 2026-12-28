//! Goals a project keeps in Markdown, and which work items cite them. A goal has an id, an outcome and a success check. An item
//! cites it by naming the id in its text or in a "Goal" column; that says what its author meant it for, not that it serves the goal.

use crate::parse::{clean, is_separator, norm, row_id, split_row};
use crate::planning::Planned;
use crate::Item;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

/// The most goals kept for one project.
pub const MAX_GOALS: usize = 100;

/// Files read by their name when the manifest does not list them.
pub const NAMED: [&str; 2] = ["GOALS.md", "docs/GOALS.md"];

/// A goal. The texts are as private as an item's text.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub text: String,
    /// How one would know that it is reached. `None`: not written down.
    pub check: Option<String>,
    pub file: String,
    pub line: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnknownGoal {
    /// `Item::id` of the row that names it.
    pub item: String,
    pub goal: String,
}

/// The goals of a project and the items that cite them. Empty for a project without goals.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Goals {
    pub list: Vec<Goal>,
    /// `Item::id` to the ids of the goals it names.
    pub cited: BTreeMap<String, Vec<String>>,
    /// Goal ids that an item names and no goal has.
    pub unknown: Vec<UnknownGoal>,
}

const CHECKS: [&str; 10] = [
    "success check",
    "check",
    "success",
    "success criteria",
    "measure",
    "metric",
    "measured by",
    "done when",
    "how we know",
    "key result",
];

pub(crate) fn said(s: &str) -> Option<String> {
    let s = clean(s);
    (!matches!(s.as_str(), "" | "-" | "—" | "–" | "?" | "TBD" | "tbd")).then_some(s)
}

/// "Faster start. Success check: under a second" as outcome and check.
fn split_check(body: &str) -> (String, Option<String>) {
    match check_mark(body) {
        Some(m) => (body[..m.start].into(), said(&body[m.end..])),
        None => (body.into(), None),
    }
}

/// Where the words "Success check:" are in a list row, with what parts them from the outcome.
fn check_mark(body: &str) -> Option<Range<usize>> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| {
        // "a health check: every service" is an outcome: a word alone needs a stop, a dash or bold before it
        let (one, more): (Vec<&str>, Vec<&str>) = CHECKS.iter().partition(|w| !w.contains(' '));
        let more = more.join("|").replace(' ', r"\s+");
        Regex::new(&format!(
            r"(?i)(?:[\s.;,(–—-]+(?:\*\*|__)?(?:{more})|(?:[.;,(–—-]\s*(?:\*\*|__)?|\s(?:\*\*|__))(?:{}))(?:\*\*|__)?\s*:(?:\*\*|__)?\s*",
            one.join("|")
        ))
        .unwrap()
    });
    r.find(body).map(|m| m.range()).filter(|m| m.start > 0)
}

/// A list row: its mark, and what it says.
fn list_row() -> &'static Regex {
    static ROW: OnceLock<Regex> = OnceLock::new();
    ROW.get_or_init(|| {
        Regex::new(r"^ ?(?:[-*+]|\d+[.)])\s+(?:\[([ xX~/\-])\]\s+)?(.*\S)\s*$").unwrap()
    })
}

/// Where a list row has what it says, and in it the words "Success check:".
pub(crate) fn in_list_row(line: &str) -> Option<(Range<usize>, Option<Range<usize>>)> {
    let body = list_row().captures(line)?.get(2)?.range();
    let mark = check_mark(&line[body.clone()]);
    let mark = mark.map(|m| body.start + m.start..body.start + m.end);
    Some((body, mark))
}

/// (id, outcome, check) columns and the width.
type Columns = (Option<usize>, usize, Option<usize>, usize);

/// The columns of a table with this header, or `None` for one without goals.
pub(crate) fn columns(cells: &[String]) -> Option<Columns> {
    let n: Vec<String> = cells.iter().map(|c| norm(c)).collect();
    let is = |words: &[&str]| {
        n.iter()
            .position(|h| words.iter().any(|w| *h == format!(" {w} ")))
    };
    // the plainest name wins: "Goal" beside "Outcome" holds the ids
    let outcomes = ["outcome", "objective", "description", "what", "goal"];
    let text = outcomes.iter().find_map(|w| is(&[w]));
    let id = is(&["id", "goal id", "no", "ref"])
        .or_else(|| cells.iter().position(|c| c == "#"))
        .or_else(|| is(&["goal"]).filter(|g| Some(*g) != text));
    text.map(|t| (id, t, is(&CHECKS), cells.len()))
}

/// Every goal of a goals file that has an id: table rows by the names of the columns, and list rows that begin with an id.
pub fn parse(file: &str, text: &str) -> Vec<Goal> {
    parse_all(file, text).0
}

/// As [`parse`], and how many rows have no id, so that it cannot be told whether they are goals.
pub(crate) fn parse_all(file: &str, text: &str) -> (Vec<Goal>, usize) {
    let mut out: Vec<Goal> = vec![];
    let mut unnamed = 0;
    let mut add = |id: Option<String>, text: Option<String>, check: Option<String>, line: usize| {
        let (id, text) = match (id, text) {
            (Some(id), Some(text)) => (id, text),
            (None, Some(_)) => {
                unnamed += 1;
                return;
            }
            _ => return,
        };
        // the first goal with an id has it
        if out.len() < MAX_GOALS && !out.iter().any(|g| g.id == id) {
            out.push(Goal {
                id,
                text,
                check,
                file: file.into(),
                line: line as u32,
            });
        }
    };
    // `Some(None)` is a table without goals
    let mut table: Option<Option<Columns>> = None;
    let (mut in_code, mut in_comment) = (false, false);
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        in_comment |= t.starts_with("<!--");
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if in_code {
            continue;
        }
        if t.starts_with('|') {
            let cells: Vec<String> = split_row(&line.replace("\\|", "\u{1}"))
                .into_iter()
                .map(|c| c.replace('\u{1}', "|"))
                .collect();
            match table {
                None => table = Some(columns(&cells)),
                Some(Some((id, outcome, check, width)))
                    if !is_separator(&cells) && cells.len() <= width =>
                {
                    let cell = |ix: usize| cells.get(ix).and_then(|c| said(c));
                    let text = cell(outcome);
                    let own = id.and_then(cell).and_then(|c| row_id(&c));
                    let own = own.or_else(|| text.as_deref().and_then(row_id));
                    add(own, text, check.and_then(cell), i + 1);
                }
                _ => {}
            }
            continue;
        }
        table = None;
        let Some(c) = list_row().captures(line) else {
            continue;
        };
        if c.get(1).is_some_and(|m| m.as_str() == "-") {
            continue; // withdrawn
        }
        let (text, check) = split_check(&c[2]);
        let text = clean(&text);
        let Some(id) = row_id(&text) else {
            add(None, said(&text), check, i + 1);
            continue;
        };
        let rest = text
            .trim_start_matches(['[', ' '])
            .strip_prefix(id.as_str())
            .unwrap_or(&text)
            .trim_start_matches([']', ':', '.', ')', ' ', '-', '–', '—'])
            .to_string();
        add(Some(id), said(&rest), check, i + 1);
    }
    (out, unnamed)
}

/// The goals a project's files hold now, from the files its manifest lists or else from the usual names.
pub fn read(root: &Path) -> Vec<Goal> {
    look(root).goals
}

/// What the goals files hold, and what keeps it from being the whole answer.
#[derive(Default)]
pub(crate) struct Look {
    pub goals: Vec<Goal>,
    /// Rows without an id.
    pub unnamed: usize,
    /// The files that were looked at.
    pub files: Vec<String>,
    /// Those that are there and could not be read.
    pub unread: Vec<String>,
}

pub(crate) fn look(root: &Path) -> Look {
    let mut out = Look::default();
    for rel in files(&crate::manifest::read(root)) {
        let Some(file) = crate::manifest::resolve_inside(root, &rel) else {
            continue;
        };
        let text = Some(file)
            .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 600_000))
            .and_then(|f| std::fs::read_to_string(f).ok());
        out.files.push(rel.clone());
        if text.is_none() {
            out.unread.push(rel.clone());
        }
        let (goals, unnamed) = parse_all(&rel, &text.unwrap_or_default());
        add(&mut out.goals, goals);
        out.unnamed += unnamed;
    }
    out
}

/// The goals files of a project: declared ones, then the usual names the manifest does not list under another kind.
pub fn files(manifest: &crate::manifest::ManifestState) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut other: Vec<String> = vec![];
    if let crate::manifest::ManifestState::Valid(m) = manifest {
        for t in &m.trackers {
            let rel = t.path.trim_start_matches("./").to_string();
            if t.kind == crate::manifest::TrackerKind::Goals {
                out.push(rel);
            } else {
                other.push(rel);
            }
        }
    }
    for rel in NAMED {
        if !out
            .iter()
            .chain(&other)
            .any(|o| o.eq_ignore_ascii_case(rel))
        {
            out.push(rel.to_string());
        }
    }
    out
}

/// Add goals whose id is not there yet.
pub fn add(all: &mut Vec<Goal>, more: Vec<Goal>) {
    for g in more {
        if all.len() < MAX_GOALS && !all.iter().any(|x| x.id == g.id) {
            all.push(g);
        }
    }
}

pub(crate) fn ids_in(text: &str) -> BTreeSet<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| {
        Regex::new(r"(?:^|[^A-Za-z0-9_/#-])([A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})").unwrap()
    });
    r.captures_iter(text)
        .filter_map(|c| c.get(1))
        .filter(|m| {
            // `Q5` is not in `Q5-b`, `G1.2` or `G1a`; a full stop at the end of a sentence is fine.
            // `…` is where a long row was cut, maybe inside the id
            let mut after = text[m.end()..].chars();
            match after.next() {
                Some('.') => !after.next().is_some_and(|c| c.is_ascii_alphanumeric()),
                Some(c) => !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '…')),
                None => true,
            }
        })
        .map(|m| m.as_str().to_string())
        .collect()
}

/// The ids a row names. Its own id is its name, not a goal it is for.
fn named_by(text: &str, own: Option<&str>) -> BTreeSet<String> {
    let mut ids = ids_in(text);
    if let Some(own) = own {
        ids.remove(own);
    }
    ids
}

/// The goals that approved items name, by the whole rows as the project's files hold them now; the text of an approval is
/// shortened. A row that is not there any more is judged by what was approved.
pub fn of_items(root: &Path, items: &[crate::handoff::ApprovedItem]) -> Vec<Goal> {
    let mut all = read(root);
    if all.is_empty() {
        return all;
    }
    let mut rows = crate::scan::task_rows(root);
    for (n, r) in rows.iter_mut().enumerate() {
        r.id = format!("i{n}");
    }
    let planned = crate::planning::read(root, &rows).planned;
    let mut ids = BTreeSet::new();
    for i in items {
        let same = |r: &&Item| r.file == i.file && r.hash == i.hash;
        // rows can begin with the same cells
        let whole = |r: &&Item| same(r) && r.title() == i.title() && r.done_when == i.done_when;
        let row = rows
            .iter()
            .find(|r| whole(r) && r.line == i.line)
            .or_else(|| rows.iter().find(whole))
            .or_else(|| rows.iter().find(|r| same(r) && r.line == i.line))
            .or_else(|| rows.iter().find(same));
        ids.extend(match row {
            Some(r) => goals_of(r, &planned),
            None => {
                // the text has the goal of a column, which the title leaves out
                let text = format!("{}; {}", i.title(), crate::done_when::split(&i.text).0);
                named_by(&text, row_id(i.title()).as_deref())
            }
        });
    }
    all.retain(|g| ids.contains(&g.id));
    all
}

/// The goals a row names. The one it is marked with counts also where the row has the same id itself.
fn goals_of(it: &Item, planned: &BTreeMap<String, Planned>) -> BTreeSet<String> {
    let mut ids = named_by(it.whole(), it.row_id.as_deref());
    let goal = planned.get(&it.id).and_then(|p| p.goal.as_deref());
    ids.extend(ids_in(goal.unwrap_or_default()));
    ids
}

/// What a row says, with the goal of its column, which its text may not have.
fn with_goal(it: &Item, planned: &BTreeMap<String, Planned>) -> String {
    let goal = planned.get(&it.id).and_then(|p| p.goal.as_deref());
    let mut out = it.whole().to_string();
    let goal = goal.unwrap_or_default();
    // "Pass SOC2 by Q3" names no goal that is missing
    let word = if crate::planning::is_goal_ids(goal) {
        "goal "
    } else {
        ""
    };
    for id in ids_in(goal) {
        out.push_str(&format!("; {word}{id}"));
    }
    out
}

/// Letters of an id: `G` of `G12`, `GOAL-` of `GOAL-3`.
fn prefix(id: &str) -> &str {
    id.trim_end_matches(|c: char| c.is_ascii_digit())
}

/// Tie items to goals. An id that no goal has is reported when a row says "goal" before it, or when it is numbered like the
/// goals and no row of the project is numbered so.
pub fn tie(list: Vec<Goal>, items: &[Item], planned: &BTreeMap<String, Planned>) -> Goals {
    static R: OnceLock<Regex> = OnceLock::new();
    let said = R.get_or_init(|| {
        Regex::new(r"(?i)\bgoals?\s*:?\s+(?-i:([A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5}))\b").unwrap()
    });
    let mut g = Goals {
        list,
        ..Goals::default()
    };
    if g.list.is_empty() {
        return g;
    }
    let known: BTreeSet<&str> = g.list.iter().map(|x| x.id.as_str()).collect();
    let rows: BTreeSet<&str> = items.iter().filter_map(|i| i.row_id.as_deref()).collect();
    let row_kinds: BTreeSet<&str> = rows.iter().map(|r| prefix(r)).collect();
    let kinds: BTreeSet<&str> = known
        .iter()
        .map(|id| prefix(id))
        .filter(|k| !row_kinds.contains(k))
        .collect();
    for it in items {
        let text = &with_goal(it, planned);
        let ids = goals_of(it, planned);
        let cited: Vec<String> = g
            .list
            .iter()
            .filter(|x| ids.contains(&x.id))
            .map(|x| x.id.clone())
            .collect();
        let named: BTreeSet<&str> = said
            .captures_iter(text)
            .filter_map(|c| c.get(1))
            .map(|m| m.as_str())
            .collect();
        for id in ids.iter().filter(|id| !known.contains(id.as_str())) {
            let like_a_goal = kinds.contains(prefix(id));
            if (named.contains(id.as_str()) || like_a_goal) && !rows.contains(id.as_str()) {
                g.unknown.push(UnknownGoal {
                    item: it.id.clone(),
                    goal: id.clone(),
                });
            }
        }
        if !cited.is_empty() {
            g.cited.insert(it.id.clone(), cited);
        }
    }
    g
}

#[cfg(test)]
#[path = "goals_tests.rs"]
mod tests;
