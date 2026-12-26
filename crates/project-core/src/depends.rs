//! Which other items a row says it waits for: "depends on X, and after Y" in its words, or the "Depends on" column of its table.
//! Read-only text matching. What a row names is looked up among the project's own items; what names nothing is left alone.

use crate::model::{Item, Kind, State};
use crate::parse::{norm, row_id};
use regex::Regex;
use std::ops::Range;
use std::sync::OnceLock;

fn says() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bdepend(?:s|ent)\s+(?:on|upon)\s+").unwrap())
}

/// "and", "after" and "and after" in front of a further name.
fn joined() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)^\s*(?:and\s+(?:then\s+)?(?:after\s+|on\s+|upon\s+)?|after\s+)").unwrap()
    })
}

fn between() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\s+(?:and|&|\+)\s+").unwrap())
}

/// A further name without the words in front of it: "after MP8", "depends on MP8", "on MP8".
fn further(part: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let on =
        R.get_or_init(|| Regex::new(r"(?i)^\s*(?:(?:also\s+)?depends\s+)?(?:on|upon)\s+").unwrap());
    let part = joined().replace(part, "");
    on.replace(&part, "").trim().to_string()
}

/// The normalised title of an item, without its id and its priority.
fn title(it: &Item, text: &str) -> String {
    let id = it.row_id.as_deref().map(norm);
    let t = id.and_then(|id| text.strip_prefix(id.trim_end()));
    let t = t.unwrap_or(text);
    let p = ["p0", "p1", "p2", "p3"].iter();
    let cut = p.filter_map(|p| t.strip_prefix(&format!(" {p}"))).next();
    cut.filter(|t| t.starts_with(' ')).unwrap_or(t).to_string()
}

/// How sure it is that the words are the name of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Right after "depends on": any item with these words in it.
    First,
    /// After ", and after": the same, for two words or more.
    Joined,
    /// A bare part of a list, or a cell of a table: only an id, or how an item starts. It may as well be another remark.
    Bare,
}

#[derive(Clone, Debug)]
struct Name {
    raw: String,
    at: Range<usize>,
    how: How,
}

/// The names in the running text of a row, in order.
fn in_text(text: &str) -> Vec<Name> {
    let mut out: Vec<Name> = vec![];
    let mut from = 0;
    while let Some(m) = says().find_at(text, from) {
        let mut pos = m.end();
        let mut how = How::First;
        from = loop {
            let len = text[pos..].find(['.', ';', ',', '(', ')']);
            let end = len.map_or(text.len(), |l| pos + l);
            let part = &text[pos..end];
            // a second "depends on" is a list of its own
            if how != How::First && says().is_match(part) {
                break pos;
            }
            let word = joined().find(part).map_or(0, |j| j.end());
            let (skip, how_now) = match how {
                How::First => (0, How::First),
                _ if word > 0 => (word, How::Joined),
                _ => (0, How::Bare),
            };
            out.push(Name {
                raw: part[skip..].trim().to_string(),
                at: pos..end,
                how: how_now,
            });
            how = How::Bare;
            match text[end..].chars().next() {
                Some(',') => pos = end + 1,
                // a remark in brackets, and then the list may go on
                Some('(') => {
                    let Some(close) = text[end..].find(')') else {
                        break text.len();
                    };
                    let rest = &text[end + close + 1..];
                    let at = text.len() - rest.len();
                    if let Some(r) = rest.trim_start().strip_prefix(',') {
                        pos = text.len() - r.len();
                    } else if joined().is_match(rest) {
                        pos = at;
                    } else {
                        break at;
                    }
                }
                _ => break end,
            }
        };
    }
    out
}

/// The names in the "Depends on" cell of a table row.
fn in_cell(cell: &str) -> Vec<Name> {
    static BRACKETS: OnceLock<Regex> = OnceLock::new();
    let b = BRACKETS.get_or_init(|| Regex::new(r"\([^)]*\)").unwrap());
    b.replace_all(cell, " ")
        .split([',', ';'])
        .map(|part| Name {
            raw: further(part),
            at: 0..0,
            how: How::Bare,
        })
        .collect()
}

fn names_of(it: &Item) -> Vec<Name> {
    // the long form, without its marks: the short one may end before the name does
    let long = it.full_text.as_ref();
    let long = long.map(|t| t.replace("**", "").replace("__", "").replace('`', ""));
    let mut out = in_text(long.as_deref().unwrap_or(&it.text));
    out.extend(it.depends.as_deref().map(in_cell).unwrap_or_default());
    out
}

/// The column of a table that names what a row waits for.
pub(crate) fn column(header: &[String]) -> Option<usize> {
    header.iter().position(|c| {
        let n = norm(c);
        [
            "depends",
            "dependency",
            "dependencies",
            "blocked by",
            "waits on",
            "waits for",
        ]
        .iter()
        .any(|w| n.starts_with(&format!(" {w} ")))
    })
}

/// What to look for in a normalised text to find the normalised, trimmed `want`, at the start of it or anywhere. A word with a
/// digit is taken whole: "AR1" is not in "AR12".
fn pattern(want: &str, at_start: bool) -> String {
    let digit = |w: Option<&str>| w.is_some_and(|w| w.chars().any(|c| c.is_ascii_digit()));
    let space = |yes: bool| if yes { " " } else { "" };
    let (first, last) = (want.split(' ').next(), want.split(' ').next_back());
    format!(
        "{}{want}{}",
        space(at_start || digit(first)),
        space(digit(last))
    )
}

/// Whether `it` is called `want` (normalised). A name found only in what the row says about its own dependency does not
/// count: rows that wait for the same item would name each other. A title may itself hold the words "depends on".
pub(crate) fn is_called(it: &Item, want: &str) -> bool {
    let want = pattern(want, false);
    if !norm(&it.text).contains(&want) {
        return false;
    }
    let own: Vec<Name> = in_text(&it.text)
        .into_iter()
        .filter(|n| n.how != How::Bare)
        .collect();
    let mut rest = it.text.clone();
    for n in own.iter().rev() {
        rest.replace_range(n.at.clone(), " ");
    }
    norm(&says().replace_all(&rest, " ")).contains(&want)
        || !own.iter().any(|n| norm(&n.raw).contains(&want))
}

/// Only items that live in a file of the project can go into a run: not code TODOs, GitHub issues or a spec's status summary.
pub(crate) fn queueable(i: &Item) -> bool {
    !matches!(i.kind, Kind::CodeTodo | Kind::Issue | Kind::Spec)
}

fn open_first(found: Vec<&Item>) -> Option<&Item> {
    let open = found.iter().find(|o| o.state != State::Done);
    open.or(found.first()).copied()
}

/// A project's items, ready to be looked up by name.
pub struct Named<'a> {
    /// Each with its normalised text, and that without its id and priority.
    items: Vec<(&'a Item, String, String)>,
}

impl<'a> Named<'a> {
    pub fn new(items: &'a [Item]) -> Named<'a> {
        let own = items.iter().filter(|i| queueable(i));
        Named {
            items: own
                .map(|i| {
                    let text = norm(&i.text);
                    let title = title(i, &text);
                    (i, text, title)
                })
                .collect(),
        }
    }

    /// The unfinished items that `it` says it waits for, each once, in the order it names them.
    pub fn waits_for(&self, it: &Item) -> Vec<&'a Item> {
        let mut out: Vec<&Item> = vec![];
        for n in names_of(it) {
            for o in self.find(it, &n) {
                if o.state != State::Done && !out.iter().any(|x| x.id == o.id) {
                    out.push(o);
                }
            }
        }
        out
    }

    fn find(&self, it: &Item, n: &Name) -> Vec<&'a Item> {
        if let Some(o) = self.one(it, n) {
            return vec![o];
        }
        // "MP7 and MP8" is two names, unless an item is called that. An id says which item it is, also when the words after it
        // changed since
        let parts = between().split(&n.raw).map(|p| Name {
            raw: further(p),
            at: 0..0,
            how: How::Bare,
        });
        parts
            .filter_map(|p| self.one(it, &p).or_else(|| self.by_id(it, &p.raw)))
            .collect()
    }

    /// The item with the id that `raw` starts with. Two files can use the same ids: those of its own file go first.
    fn by_id(&self, it: &Item, raw: &str) -> Option<&'a Item> {
        let id = row_id(raw)?;
        let all: Vec<&Item> = self.others(it).map(|(o, ..)| *o).collect();
        let all = all.into_iter().filter(|o| o.row_id.as_ref() == Some(&id));
        let (here, there) = all.partition(|o| o.file == it.file);
        open_first(here).or_else(|| open_first(there))
    }

    fn others(&self, it: &Item) -> impl Iterator<Item = &(&'a Item, String, String)> {
        let id = it.id.clone();
        self.items.iter().filter(move |(o, ..)| o.id != id)
    }

    /// The item that is meant. An unfinished one goes first where several have the name; a finished one means that nothing is
    /// left to wait for, whatever else mentions it.
    fn one(&self, it: &Item, n: &Name) -> Option<&'a Item> {
        let want = norm(&n.raw);
        let want = want.trim();
        let several = want.contains(' ');
        if row_id(&n.raw).is_some_and(|id| id == n.raw) {
            if let Some(o) = self.by_id(it, &n.raw) {
                return Some(o);
            }
        }
        if several {
            let p = pattern(want, true);
            let starts = self
                .others(it)
                .filter(|(_, text, title)| text.starts_with(&p) || title.starts_with(&p));
            let found = open_first(starts.map(|(o, ..)| *o).collect());
            if found.is_some() {
                return found;
            }
        }
        let loose = match n.how {
            How::First => want.chars().count() >= 3,
            How::Joined => several,
            How::Bare => false,
        };
        let p = pattern(want, false);
        let mut called = self.others(it).filter(|(o, text, _)| {
            o.state != State::Done && text.contains(&p) && is_called(o, want)
        });
        loose.then(|| called.next().map(|(o, ..)| *o)).flatten()
    }

    /// Words for `it` that a new row can put after "depends on" and that mean this item and no other. `None` when there are none.
    pub fn name_for(&self, it: &Item) -> Option<String> {
        let head = it.text.split(['.', ';', ',', '(', ')', ':', '…']).next();
        let head = head.unwrap_or("").trim();
        let mut short = String::new();
        for w in head.split_whitespace() {
            if short.chars().count() + w.chars().count() > 60 {
                break;
            }
            if !short.is_empty() {
                short.push(' ');
            }
            short.push_str(w);
        }
        let id = it.row_id.clone().unwrap_or_default();
        [short, head.to_string(), id]
            .into_iter()
            .find(|name| self.means_only(name, it))
    }

    fn means_only(&self, name: &str, it: &Item) -> bool {
        let want = norm(name);
        let want = want.trim();
        if want.chars().count() < 2 || crate::queue::stops(name) {
            return false;
        }
        let row = format!("Something new, depends on {name}, and after {name}");
        let probe = Item {
            id: "new".into(),
            row_id: None,
            file: String::new(),
            text: row,
            full_text: None,
            depends: None,
            ..it.clone()
        };
        let p = pattern(want, true);
        let starts = |text: &str, title: &str| text.starts_with(&p) || title.starts_with(&p);
        self.waits_for(&probe).iter().map(|o| &o.id).eq([&it.id])
            && !self
                .items
                .iter()
                .any(|(o, text, title)| o.id != it.id && starts(text, title))
    }
}

/// The items of other projects that `it` names, as "project: item": both normalised.
pub(crate) fn in_other_projects(it: &Item) -> Vec<(String, String)> {
    names_of(it)
        .iter()
        .filter_map(|n| n.raw.split_once(':'))
        .map(|(p, i)| (norm(p).trim().to_string(), norm(i).trim().to_string()))
        .collect()
}

#[cfg(test)]
#[path = "depends_tests.rs"]
mod tests;
