//! Who an item is for, when it is due and which milestone it belongs to, where a tracker says so
//! (docs/specs/managed-program.md, 6.4): an "Owner", "Due" or "Milestone" table column, or `(owner: …)`,
//! `(due: 2027-01-15)` or `(milestone: …)` in a row. A date is what was typed; nothing is forecast or guessed.

use crate::parse::{clean, is_separator, norm, split_row};
use crate::Item;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::OnceLock;

/// What one row says. `owner` and `milestone` are as private as an item's text.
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
}

const MAX_FIELD: usize = 80;

impl Planned {
    /// The first value of a field stands: a column is read before the text of the row.
    fn put(&mut self, field: &str, value: &str) {
        let Some(value) = crate::goals::said(value) else {
            return;
        };
        let value: String = value.chars().take(MAX_FIELD).collect();
        match field {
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
        _ => None,
    }
}

/// The cells of those columns, by line number (from 1).
type Cells = BTreeMap<u32, Vec<(&'static str, String)>>;

fn columns(text: &str) -> Cells {
    let mut out = BTreeMap::new();
    let mut at: Vec<(usize, &'static str)> = Vec::new();
    let mut in_code = false;
    let lines: Vec<&str> = text.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
        }
        if in_code || !t.starts_with('|') {
            at.clear();
            continue;
        }
        let cells = split_row(line);
        if is_separator(&cells) {
            continue;
        }
        if lines
            .get(n + 1)
            .is_some_and(|next| is_separator(&split_row(next)))
        {
            at = cells
                .iter()
                .enumerate()
                .filter_map(|(c, h)| Some((c, field_of(h)?)))
                .collect();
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

fn tokens(planned: &mut Planned, text: &str) {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"(?i)\((owner|due|milestone):\s*([^()]+)\)").unwrap());
    for c in r.captures_iter(text) {
        planned.put(&c[1].to_lowercase(), c[2].trim());
    }
}

/// What the rows of `items` say, by `Item::id`. A row that says nothing is left out.
pub fn read(root: &Path, items: &[Item]) -> BTreeMap<String, Planned> {
    let mut tables: HashMap<&str, Cells> = HashMap::new();
    let mut out = BTreeMap::new();
    for it in items {
        let table = tables.entry(&it.file).or_insert_with(|| {
            crate::manifest::resolve_inside(root, &it.file)
                .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 600_000))
                .and_then(|f| std::fs::read_to_string(f).ok())
                .map(|text| columns(&text))
                .unwrap_or_default()
        });
        let mut planned = Planned::default();
        for (field, value) in table.get(&it.line).into_iter().flatten() {
            planned.put(field, value);
        }
        tokens(&mut planned, it.full_text.as_deref().unwrap_or(&it.text));
        if planned != Planned::default() {
            out.insert(it.id.clone(), planned);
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
        let map = read(t.path(), &items);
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
