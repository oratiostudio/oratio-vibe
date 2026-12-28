//! What a tracker says of an item's priority (docs/specs/companion.md, section 10), in one strict form: `(goal: G1)`, `(value: high)` and
//! `(effort: small)` at the very end of a list row, or alone in a table column named Goal, Value or Effort; and the cut line of the
//! first release. They are taken out before anything else is read, so a row with them is read as the same row without them: its text, hash,
//! approval, name and what it waits for. All that is written in another way is text as any other.

use crate::parse::{clean, is_blank, is_code_in_text, norm};
use regex::Regex;
use serde::Serialize;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// Ids, with a ", " between them. Not whether there are such goals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// `high`, `medium` or `low`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// `small`, `medium` or `large`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

const FIELDS: [&str; 3] = ["goal", "value", "effort"];

impl Marks {
    fn field(&mut self, name: &str) -> &mut Option<String> {
        match name {
            "goal" => &mut self.goal,
            "value" => &mut self.value,
            _ => &mut self.effort,
        }
    }
}

/// What is written for a field, if it is one of the words or ids that it can have.
fn read(field: &str, said: &str) -> Option<String> {
    static IDS: OnceLock<Regex> = OnceLock::new();
    const ID: &str = r"(?:[A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})";
    let ids = IDS.get_or_init(|| Regex::new(&format!(r"^{ID}(?:\s*,\s*{ID})*$")).unwrap());
    let said = said.trim();
    let words: &[&str] = match field {
        "goal" => {
            let all = said.split(',').map(str::trim).collect::<Vec<_>>();
            // an open question, a pull request or a priority is no goal: it can hold the row, so it stays in its text
            let other = crate::queue::stops(said) || crate::org::priority_of(said).is_some();
            return (ids.is_match(said) && !other).then(|| all.join(", "));
        }
        "value" => &["high", "medium", "low"],
        _ => &["small", "medium", "large"],
    };
    let word = words.iter().find(|w| w.eq_ignore_ascii_case(said));
    word.map(|w| w.to_string())
}

/// The text of a list row without the marks at its end, and what they say. Without them it has to be an item still.
pub fn split_end(text: &str) -> (&str, Marks) {
    static END: OnceLock<Regex> = OnceLock::new();
    let end =
        END.get_or_init(|| Regex::new(r"(?i)\s+\((goal|value|effort):\s*([^()`]+)\)\s*$").unwrap());
    let (mut own, mut marks) = (text, Marks::default());
    while let Some(c) = end.captures(own) {
        let name = c[1].to_ascii_lowercase();
        let (Some(said), None) = (read(&name, &c[2]), marks.field(&name).as_ref()) else {
            return (text, Marks::default());
        };
        *marks.field(&name) = Some(said);
        own = &own[..c.get(0).unwrap().start()];
    }
    // in code or in an acceptance check that goes on, it is what those say
    let within = own.matches('`').count() % 2 == 1 || crate::done_when::is_open(own);
    match within || clean(own).chars().count() < 3 {
        true => (text, Marks::default()),
        false => (own, marks),
    }
}

/// Where the cells of a table row are. A pipe written `\|` is part of a cell.
fn cells(line: &str) -> Vec<Range<usize>> {
    let end = line.trim_end().len();
    let mut from = line.len() - line.trim_start().len();
    from += usize::from(line[from..].starts_with('|'));
    let mut out = vec![];
    for (at, _) in line.match_indices('|') {
        if at >= from && !line[..at].ends_with('\\') {
            out.push(from..at);
            from = at + 1;
        }
    }
    if from < end {
        out.push(from..end);
    }
    out
}

/// The columns of a table that hold marks. The first one names the row, whatever it is called.
#[derive(Default)]
pub struct Columns {
    at: Vec<(usize, &'static str)>,
    width: usize,
}

impl Columns {
    pub fn of(header: &str) -> Columns {
        let cells = cells(header);
        let field = |c: &Range<usize>| {
            let name = norm(&header[c.clone()]);
            let name = name.trim();
            let name = if name == "goals" { "goal" } else { name };
            FIELDS.into_iter().find(|f| *f == name)
        };
        let named = cells.iter().enumerate().skip(1);
        let at: Vec<_> = named.filter_map(|(n, c)| Some((n, field(c)?))).collect();
        Columns {
            // of two columns with one name nothing says which counts
            at: match FIELDS
                .iter()
                .all(|f| at.iter().filter(|a| a.1 == *f).count() < 2)
            {
                true => at,
                false => vec![],
            },
            width: cells.len(),
        }
    }

    /// The row with spaces in place of its marks, so that places in it stay where they are, and what they say.
    pub fn take<'a>(&self, line: &'a str) -> (Cow<'a, str>, Marks) {
        let (mut own, mut marks) = (Cow::Borrowed(line), Marks::default());
        let cells = cells(line);
        // in a row of another width nothing says which cell is which
        if cells.len() != self.width {
            return (own, marks);
        }
        for (n, name) in &self.at {
            let at = cells[*n].clone();
            // a link is no mark: nobody would see where it goes
            let said = line[at.clone()].trim().trim_matches(['*', '_', '`']);
            if let Some(said) = read(name, said) {
                *marks.field(name) = Some(said);
                own.to_mut()
                    .replace_range(at.clone(), &" ".repeat(at.len()));
            }
        }
        (own, marks)
    }
}

/// Whether a line is the cut line of a list: a comment of its own.
pub fn is_cut_comment(line: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^\s*<!--\s*cut line: first release\s*-->\s*$").unwrap())
        .is_match(line)
}

/// The number, from 1, of the line where the first release ends: the first such comment, or row of a table that says only that.
pub fn cut_line(text: &str) -> Option<usize> {
    let (mut in_code, mut in_table) = (false, false);
    for (n, line) in text.lines().enumerate() {
        let start = line.trim_start();
        let fence = start.starts_with("```") || start.starts_with("~~~");
        if fence && !is_code_in_text(line) {
            in_code = !in_code;
        }
        let row = !in_code && start.starts_with('|');
        let cut_row = || {
            let cells = cells(line).into_iter().map(|c| line[c].trim());
            let said: Vec<_> = cells.filter(|c| !is_blank(c)).collect();
            matches!(said[..], [one] if one.eq_ignore_ascii_case("cut line: first release"))
        };
        if !in_code && (is_cut_comment(line) || row && in_table && cut_row()) {
            return Some(n + 1);
        }
        in_table = row;
    }
    None
}
