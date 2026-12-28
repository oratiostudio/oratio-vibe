//! Who an item is for, when it is due and which milestone it belongs to, where a tracker says so
//! (docs/specs/managed-program.md, 6.4): an "Owner", "Due" or "Milestone" table column, or `(owner: …)`,
//! `(due: 2027-01-15)` or `(milestone: …)` in a row. A date is what was typed; nothing is forecast or guessed.
//!
//! In the same way a row says which goal it is for, and its rough value and effort (docs/specs/companion.md, section 10): `(goal: G1)`,
//! `(value: high)`, `(effort: small)`, or a "Goal", "Value" or "Effort" column. A tracker can have a cut line for the first release
//! (see [`crate::parse::is_cut_line`]).

use crate::parse::{clean, cut_line, is_cut_line, is_only_an_id, is_task, norm, split_row};
use crate::{Item, Kind};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::OnceLock;

/// What one row says. `owner`, `milestone`, `goal` and what could not be read are as private as an item's text.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// `YYYY-MM-DD`, a day that exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    /// What was written for the date when it is no date of that form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_due: Option<String>,
    /// What was written for the goal: its id, or words that name none. [`crate::goals::tie`] looks it up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// `high`, `medium` or `low`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// `small`, `medium` or `large`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// What was written for the value or the effort when it is none of the words for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad_effort: Option<String>,
}

const MAX_FIELD: usize = 80;
/// The most goals kept of a text that is longer than that.
const MAX_IDS: usize = 20;

impl Planned {
    /// The first value of a field stands: a column is read before the text of the row.
    fn put(&mut self, field: &str, value: &str) {
        let Some(value) = crate::goals::said(value) else {
            return;
        };
        // `goals` reads no id beside a slash, which can be a path
        let whole = match field == "goal" && is_mark(field, &value) {
            true => value.replace('/', ", "),
            false => value,
        };
        let value: String = whole.chars().take(MAX_FIELD).collect();
        match field {
            "goal" => {
                let ids = crate::goals::ids_in(&whole);
                self.goal.get_or_insert(match value.len() < whole.len() {
                    // a long text keeps its ids
                    true => {
                        let ids: Vec<_> = ids.into_iter().take(MAX_IDS).collect();
                        format!("{value}… {}", ids.join(", "))
                            .trim_end()
                            .to_string()
                    }
                    false => value,
                });
            }
            "value" | "effort" => {
                let (good, bad) = match field {
                    "value" => (&mut self.value, &mut self.bad_value),
                    _ => (&mut self.effort, &mut self.bad_effort),
                };
                if good.is_none() && bad.is_none() {
                    match level(field, &value) {
                        Some(l) => *good = Some(l.into()),
                        None => *bad = Some(value),
                    }
                }
            }
            "owner" => _ = self.owner.get_or_insert(value),
            "milestone" => _ = self.milestone.get_or_insert(value),
            _ if self.due.is_none() && self.bad_due.is_none() => {
                if is_date(&value) {
                    self.due = Some(value);
                } else {
                    self.bad_due = Some(value);
                }
            }
            _ => {}
        }
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    let shaped = b.len() == 10
        && b.iter().enumerate().all(|(n, c)| match n {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (num(0..4), num(5..7), num(8..10));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 0,
    };
    (1..=days).contains(&d)
}

fn field_of(header: &str) -> Option<&'static str> {
    match norm(header).trim() {
        "owner" => Some("owner"),
        "due" | "due date" => Some("due"),
        "milestone" => Some("milestone"),
        "goal" | "goals" => Some("goal"),
        "value" => Some("value"),
        "effort" => Some("effort"),
        _ => None,
    }
}

/// The one word for a rough value or effort, from the few that are read.
fn level(field: &str, said: &str) -> Option<&'static str> {
    let said = said.trim().to_lowercase();
    match (field, said.as_str()) {
        ("value", "high" | "h") => Some("high"),
        ("value", "low" | "l") => Some("low"),
        ("effort", "small" | "s" | "xs" | "low") => Some("small"),
        ("effort", "large" | "l" | "xl" | "high") => Some("large"),
        ("value" | "effort", "medium" | "med" | "m") => Some("medium"),
        _ => None,
    }
}

/// The field each column of a table holds. A "Goal" column in front names the row, unless the table has a column for ids and one for the task:
/// it is then no mark on an item.
fn fields(header: &[String]) -> Vec<Option<&'static str>> {
    let names = |h: &String| {
        !is_only_an_id(h)
            && field_of(h).is_none()
            && !crate::done_when::is_header(h)
            && ![
                "id", "no", "nr", "ref", "status", "state", "progress", "priority", "prio",
            ]
            .contains(&norm(h).trim())
    };
    let id = |h: &String| h.trim() == "#" || ["id", "no", "nr", "ref"].contains(&norm(h).trim());
    let task = header.iter().any(|h| is_task(h)) && header.iter().any(id);
    let first = header.iter().position(names);
    let of = |(n, h): (usize, &String)| {
        field_of(h).filter(|f| *f != "goal" || task || first.is_some_and(|at| at < n))
    };
    header.iter().enumerate().map(of).collect()
}

/// A "Goal" column whose words take the place of a cell in the title, as those of any other column do.
const GOAL_TEXT: &str = "goal text";

/// How many of these cells, the marks left out, make up the title: up to the second one that is in no column for marks. What cannot be read as a
/// mark is kept, but takes the place of no other cell, which can say that the row is blocked.
pub(crate) fn title_len(columns: &[Option<&'static str>], cells: &[(usize, &str)]) -> usize {
    let mut own = cells
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| !is_aside(columns, *n));
    own.nth(1).map_or(cells.len(), |(at, _)| at + 1)
}

pub(crate) fn is_aside(columns: &[Option<&'static str>], n: usize) -> bool {
    columns
        .get(n)
        .copied()
        .flatten()
        .is_some_and(|f| f != GOAL_TEXT)
}

/// The columns of a table whose cells can be marks: a goal, a value or an effort.
pub(crate) fn mark_columns(header: &[String]) -> Vec<Option<&'static str>> {
    let task = header.iter().rposition(|h| is_task(h));
    let of = |(n, f): (usize, Option<&'static str>)| match f? {
        // its words are what the row is about where no column for the task follows
        "goal" if task.is_none_or(|t| t < n) => Some(GOAL_TEXT),
        f => Some(f).filter(|f| matches!(*f, "goal" | "value" | "effort")),
    };
    fields(header).into_iter().enumerate().map(of).collect()
}

/// Whether a cell of such a column says nothing but the mark. Any other words there stay part of the row: they can say that it is blocked.
fn is_mark(field: &str, cell: &str) -> bool {
    static IDS: OnceLock<Regex> = OnceLock::new();
    let cell = clean(cell);
    if field != "goal" && field != GOAL_TEXT {
        return level(field, &cell).is_some();
    }
    let ids = IDS.get_or_init(|| {
        let id = r"(?:[A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})";
        Regex::new(&format!(r"^{id}(?:(?:\s*[,;/&+]\s*|\s+(?:and\s+)?){id})*$")).unwrap()
    });
    ids.is_match(&cell) && crate::org::priority_of(&cell).is_none() && !crate::queue::stops(&cell)
}

/// Which of these cells of a row, each with its column, are marks. None where the row has nothing else.
pub(crate) fn marks(columns: &[Option<&'static str>], cells: &[(usize, &str)]) -> Vec<usize> {
    let is = |(n, c): &&(usize, &str)| {
        let field = columns.get(*n).copied().flatten();
        field.is_some_and(|f| is_mark(f, c))
    };
    let found: Vec<usize> = cells.iter().filter(is).map(|(n, _)| *n).collect();
    match found.len() < cells.len() {
        true => found,
        false => vec![],
    }
}

/// A text without its `(goal: …)`, `(value: …)` and `(effort: …)`. One that is no goal id and no level stays: `(value: 30s)` can be what tells
/// two rows apart.
pub(crate) fn without_marks(text: &str) -> String {
    without_marks_but(text, "")
}

/// Whether a goal is given as ids alone, and not as words that can hold what only looks like one.
pub(crate) fn is_goal_ids(said: &str) -> bool {
    is_mark("goal", said)
}

/// What a text says in its `(goal: …)`.
pub(crate) fn goal_in(text: &str) -> Option<String> {
    let mut marks = rough().captures_iter(text);
    let goal = marks.find(|c| field_of(&c[1]) == Some("goal"));
    goal.map(|c| c[2].trim().to_string())
}

/// How many of these marks in `text` are only quoted, between two backticks, in `line`: the row as the file has it, with its check too.
fn quoted(text: &str, line: &str, mark: &str) -> usize {
    let parts: Vec<_> = line.split('`').collect();
    // what follows the last backtick is outside
    let inside = parts[..parts.len() - 1].iter().skip(1).step_by(2);
    let inside: usize = inside.map(|p| p.matches(mark).count()).sum();
    if inside == 0 {
        return 0;
    }
    let real = line.matches(mark).count() - inside;
    text.matches(mark).count().saturating_sub(real)
}

/// The same, but for those that `line`, the row as the file has it, only quotes.
pub(crate) fn without_marks_but(text: &str, line: &str) -> String {
    let r = in_brackets();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let kept = |c: &regex::Captures| {
        let at = seen.entry(c[0].trim().to_string()).or_default();
        *at += 1;
        let mark = field_of(&c[1]).is_some_and(|f| is_mark(f, &c[2]));
        match mark && *at > quoted(text, line, c[0].trim()) {
            true => String::new(),
            false => c[0].to_string(),
        }
    };
    r.replace_all(text, kept).trim().to_string()
}

fn in_brackets() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\s*\((goals?|value|effort):([^()]*)\)").unwrap())
}

/// A text without its marks, to read from it what the row waits for: a name that stood before one still ends there, and a list goes on.
pub(crate) fn with_stops(text: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for c in in_brackets().captures_iter(text) {
        let all = c.get(0).unwrap();
        if !field_of(&c[1]).is_some_and(|f| is_mark(f, &c[2])) {
            continue;
        }
        // the space before it may be left out already
        out.push_str(text.get(from..all.start()).unwrap_or_default());
        from = all.end();
        let rest = without_marks(&text[from..]);
        // the next cell of a table row
        let next = rest.trim_start_matches([' ', '—']);
        let stop = crate::depends::stop(&out, next);
        out.push_str(stop);
        if !stop.is_empty() && next.len() < rest.len() {
            let after = &text[from..];
            from += after.len() - after.trim_start_matches([' ', '—']).len();
            out.push(' ');
        }
    }
    out.push_str(&text[from..]);
    out
}

/// The line under a table's header: `|---|`, `| - |` and `| :-: |` alike, as the row parser reads them.
pub(crate) fn divider(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            c.contains('-') && c.chars().all(|c| c == '-' || c == ':')
        })
}

/// A table row's cells. A pipe written `\|` is part of a cell.
fn cells_of(line: &str) -> Vec<String> {
    split_row(&line.replace("\\|", "\u{1}"))
        .into_iter()
        .map(|c| c.replace('\u{1}', "|"))
        .collect()
}

/// The cells of those columns, by line number (from 1).
type Cells = BTreeMap<u32, Vec<(&'static str, String)>>;

fn columns(text: &str) -> Cells {
    let mut out = BTreeMap::new();
    let mut at: Vec<(usize, &'static str)> = Vec::new();
    let mut width = 0;
    let mut in_code = false;
    let lines: Vec<&str> = text.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if (t.starts_with("```") || t.starts_with("~~~")) && !crate::parse::is_code_in_text(line) {
            in_code = !in_code;
        }
        if !in_code && is_cut_line(line) {
            continue;
        }
        if in_code || !t.starts_with('|') {
            at.clear();
            continue;
        }
        let cells = cells_of(line);
        if divider(&cells) {
            continue;
        }
        if crate::parse::divided(&lines, n) {
            width = cells.len();
            at = fields(&cells)
                .into_iter()
                .enumerate()
                .filter_map(|(c, f)| Some((c, f?)))
                .collect();
            continue;
        }
        // A row of another width cannot be read by the header's places.
        if cells.len() != width {
            continue;
        }
        let found: Vec<_> = at
            .iter()
            .filter_map(|(c, f)| Some((*f, clean(cells.get(*c)?))))
            .collect();
        if !found.is_empty() {
            out.insert(n as u32 + 1, found);
        }
    }
    out
}

fn dates() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\((owner|due|milestone):\s*([^()]+)\)").unwrap())
}

fn rough() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\((goals?|value|effort):\s*([^()]+)\)").unwrap())
}

/// `line` is the row as the file has it: a token that it only quotes, between backticks, is not one.
fn tokens(planned: &mut Planned, r: &Regex, text: &str, line: &str) {
    for c in r.captures_iter(text) {
        if text.matches(&c[0]).count() > quoted(text, line, &c[0]) {
            planned.put(field_of(&c[1]).unwrap_or_default(), c[2].trim());
        }
    }
}

/// What the trackers of a project say beside its items.
#[derive(Default)]
pub struct Plan {
    /// What the rows say, by `Item::id`. A row that says nothing is left out.
    pub planned: BTreeMap<String, Planned>,
    /// The line of the cut line, by file.
    pub cuts: BTreeMap<String, u32>,
}

/// What the files of `items` say. Only trackers are read: anyone can word the title of an issue.
pub fn read(root: &Path, items: &[Item]) -> Plan {
    read_from(items, |file| {
        crate::manifest::resolve_inside(root, file)
            .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 600_000))
            .and_then(|f| std::fs::read_to_string(f).ok())
    })
}

/// The same, with the text of a file from `text_of`.
pub(crate) fn read_from(items: &[Item], text_of: impl Fn(&str) -> Option<String>) -> Plan {
    let mut files: HashMap<&str, (String, Cells)> = HashMap::new();
    let mut out = Plan::default();
    for it in items.iter().filter(|i| i.kind != Kind::Issue) {
        let (text, table) = files.entry(&it.file).or_insert_with(|| {
            let text = text_of(&it.file).unwrap_or_default();
            if let Some(line) = cut_line(&text) {
                out.cuts.insert(it.file.clone(), line);
            }
            let table = columns(&text);
            (text, table)
        });
        let mut planned = Planned::default();
        for (field, value) in table.get(&it.line).into_iter().flatten() {
            planned.put(field, value);
        }
        let line = text.lines().nth((it.line as usize).saturating_sub(1));
        tokens(&mut planned, dates(), it.whole(), line.unwrap_or_default());
        // at the end of a text that can go on over more lines, and in any cell
        let row = &it.source;
        tokens(&mut planned, rough(), &row.name, &row.row);
        if planned != Planned::default() {
            out.planned.insert(it.id.clone(), planned);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_markdown, role_for};

    fn read_text(text: &str) -> Vec<Planned> {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("ROADMAP.md"), text).unwrap();
        let mut items = parse_markdown("ROADMAP.md", text, &role_for("ROADMAP.md").unwrap());
        for (n, it) in items.iter_mut().enumerate() {
            it.id = format!("i{n}");
        }
        let map = read(t.path(), &items).planned;
        items
            .iter()
            .map(|i| map.get(&i.id).cloned().unwrap_or_default())
            .collect()
    }

    #[test]
    fn columns_and_tokens_are_read() {
        let got = read_text(
            "# Roadmap\n\n| Task | Status | Owner | Due date | Milestone |\n| --- | --- | --- | --- | --- |\n| One | todo | Ann | 2027-02-28 | v1 |\n| Two | todo | - | soon | TBD |\n\n- [ ] Three (owner: Bo) (due: 2028-02-29) (Milestone: v2)\n- [ ] Four (owner work) due 2027-01-01\n",
        );
        assert_eq!(
            (
                got[0].owner.as_deref(),
                got[0].due.as_deref(),
                got[0].milestone.as_deref()
            ),
            (Some("Ann"), Some("2027-02-28"), Some("v1"))
        );
        assert_eq!(
            got[1],
            Planned {
                bad_due: Some("soon".into()),
                ..Planned::default()
            }
        );
        assert_eq!(
            (
                got[2].owner.as_deref(),
                got[2].due.as_deref(),
                got[2].milestone.as_deref()
            ),
            (Some("Bo"), Some("2028-02-29"), Some("v2"))
        );
        assert_eq!(got[3], Planned::default());
    }

    #[test]
    fn short_dividers_pipes_and_quoted_tokens() {
        let got = read_text(
            "# Roadmap\n\n| Task | Status | Owner |\n|-|-|-|\n| Add a \\| b | todo | Ann |\n\n- [ ] Parse `(due: 2027-01-01)` in rows\n",
        );
        assert_eq!(got[0].owner.as_deref(), Some("Ann"));
        assert_eq!(got[1], Planned::default());
    }

    #[test]
    fn a_goal_a_value_and_an_effort_are_read() {
        let said = |p: &Planned| {
            let all = [&p.goal, &p.value, &p.effort, &p.bad_value, &p.bad_effort];
            all.map(|f| f.clone().unwrap_or_default())
        };
        let text = "# Roadmap\n\n| Task | Status | Goal | Value | Effort |\n|---|---|---|---|---|\n| One | todo | G1 | H | xl |\n| Two (value: low) | todo | – | huge | |\n<!-- cut line: first release -->\n| Six | todo | G2 | low | m |\n\n- [ ] Three (goal: G1, G2) (value: Medium) (Effort: small) (value: low)\n- [ ] Four `(value: high)` (effort: 2 days)\n- [ ] Five\n";
        let got: Vec<_> = read_text(text).iter().map(said).collect();
        assert_eq!(
            got,
            [
                ["G1", "high", "large", "", ""],
                ["", "", "", "huge", ""],
                ["G2", "low", "medium", "", ""],
                ["G1, G2", "medium", "small", "", ""],
                ["", "", "", "", "2 days"],
                ["", "", "", "", ""],
            ]
        );
        let items = parse_markdown("ROADMAP.md", text, &role_for("ROADMAP.md").unwrap());
        let plan = read_from(&items, |_| Some(text.into()));
        assert_eq!(plan.cuts, BTreeMap::from([("ROADMAP.md".to_string(), 7)]));
        // where it names the row, it is not what the row is for
        let own =
            "# Roadmap\n\n| Goal | Owner | Status |\n|---|---|---|\n| Open fast | Ann | todo |\n";
        assert_eq!(read_text(own)[0].goal, None);
        // one that is quoted too still counts, and a backtick alone quotes nothing
        for row in [
            "- [ ] Read `(value: high)` marks (value: high)\n",
            "- [ ] Fix ` key (value: high)\n",
        ] {
            assert_eq!(read_text(row)[0].value.as_deref(), Some("high"), "{row}");
        }
        assert_eq!(
            without_marks_but(
                "Read (value: high) marks (value: high)",
                "Read `(value: high)` marks (value: high)"
            ),
            "Read (value: high) marks"
        );
        let check = "- [ ] Parse marks (value: high) (done when: `(value: high)` is read)\n";
        assert_eq!(read_text(check)[0].value.as_deref(), Some("high"));
        // whatever stands around marks, a name before them ends or its list goes on, and nothing is cut in the wrong place
        let parts = [
            " (goal: G1)",
            " (value: high)",
            "(effort: s)",
            " — ",
            " ",
            ", and after Ä",
            " for the wäll",
            "—",
            ";",
            " (value: 30s)",
        ];
        for a in parts {
            for b in parts {
                for c in parts {
                    let text = with_stops(&format!("Door, depends on Hut{a}{b}{c} end"));
                    assert!(
                        text.starts_with("Door, depends on Hut") && text.ends_with("end"),
                        "{text}"
                    );
                    assert!(
                        !text.contains("(goal") && !text.contains("(effort"),
                        "{text}"
                    );
                }
            }
        }
        // code in a line opens no block, and a cut line under the header hides no table
        let table = "```x``` is code\n\n| Task | Goal | Status |\n<!-- cut line: first release -->\n|---|---|---|\n| Shed | G1 | todo |\n";
        assert_eq!(read_text(table)[0].goal.as_deref(), Some("G1"));
        // the id at the end of a long text counts, and one that is cut is not another one
        let long = |end: &str| {
            let text = format!("- [ ] Six (goal: {} {end})\n", "x".repeat(MAX_FIELD - 3));
            read_text(&text)[0].goal.clone().unwrap()
        };
        assert_eq!(crate::goals::ids_in(&long("G12, G3")).len(), 2);
        assert!(long("days").ends_with(" da…"), "{}", long("days"));
        // a text that goes on in the next line has them at its end; an owner is read from the first line, as before
        let got = &read_text(
            "- [ ] Cache it so that it\n  opens fast (goal: G1) (value: high) (owner: Ann)\n",
        )[0];
        assert_eq!(
            (said(got)[0].as_str(), said(got)[1].as_str(), &got.owner),
            ("G1", "high", &None)
        );
    }

    #[test]
    fn only_a_day_that_exists_is_a_date() {
        for bad in [
            "2027-02-29",
            "2027-13-01",
            "2027-04-31",
            "2027-1-1",
            "15/01/2027",
            "2027-01-00",
        ] {
            assert!(!is_date(bad), "{bad}");
        }
    }
}
