//! The Discovery page (docs/specs/companion.md, section 8): the target user, the problem, the evidence, the riskiest assumption and the
//! cheapest way to try it, as a project's `DISCOVERY.md` says them. Read-only, like the rest of the crate, and for the owner's own window:
//! nothing here goes into a hand-off, a prompt, an MCP answer or an export.
//!
//! The file is read from the folder itself: a link, on the way or at the end, is not followed.

use crate::design_doc::{front_matter, is_break, is_heading, shown};
use crate::goals::said;
use crate::parse::{plain, split_row};
use crate::program_lead::unseen;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

/// The places the file is looked for, the first that is there is read.
pub const FILES: [&str; 2] = ["DISCOVERY.md", "docs/DISCOVERY.md"];
/// A longer file is not read.
const MAX_BYTES: u64 = 200_000;
/// The longest text of a part, in characters.
const MAX_TEXT: usize = 2000;
/// Spaces kept at the start of a line.
const MAX_INDENT: usize = 8;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    User,
    Problem,
    Evidence,
    Assumption,
    Test,
}

const PARTS: [Part; 5] = [
    Part::User,
    Part::Problem,
    Part::Evidence,
    Part::Assumption,
    Part::Test,
];

/// One of the five. Without `line` no heading names it; without `text` there is nothing below its heading.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub part: Part,
    /// Lines as they are written, without Markdown's marks.
    pub text: Option<String>,
    /// The file says more.
    pub cut: bool,
    /// Of the heading.
    pub line: Option<u32>,
}

/// Why a file that is there was not read.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Unread {
    /// It is a link, or is reached through one.
    Link,
    TooLong,
    /// Not a file, not UTF-8 text, or it could not be opened.
    Unreadable,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    /// `None`: the project has no such file.
    pub file: Option<String>,
    pub unread: Option<Unread>,
    /// The five, in the order of the page.
    pub parts: Vec<Entry>,
}

/// The page as the files of a checked-out project say now.
pub fn read(root: &Path) -> Discovery {
    for rel in FILES {
        let (text, unread) = match file(root, rel) {
            Ok(None) => continue,
            Ok(Some(text)) => (text, None),
            Err(e) => (String::new(), Some(e)),
        };
        return Discovery {
            file: Some(rel.into()),
            unread,
            parts: parse(&text),
        };
    }
    Discovery {
        file: None,
        unread: None,
        parts: parse(""),
    }
}

/// The text of a file of the folder. `Ok(None)` when it is not there.
pub(crate) fn file(root: &Path, rel: &str) -> Result<Option<String>, Unread> {
    let Some(bytes) = bytes(root, rel, MAX_BYTES)? else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| Unread::Unreadable)
}

/// What a file of the folder holds, up to `max` bytes. `Ok(None)` when it is not there.
pub(crate) fn bytes(root: &Path, rel: &str, max: u64) -> Result<Option<Vec<u8>>, Unread> {
    let mut at = root.to_path_buf();
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        let meta = match std::fs::symlink_metadata(&at) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Unread::Unreadable),
        };
        let last = parts.peek().is_none();
        if meta.file_type().is_symlink() {
            // a linked folder that holds no such file says nothing
            return match last || root.join(rel).exists() {
                true => Err(Unread::Link),
                false => Ok(None),
            };
        }
        if !last && !meta.is_dir() {
            return Ok(None);
        }
        // a pipe or a device would never end
        if last && !meta.is_file() {
            return Err(Unread::Unreadable);
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // for one that was swapped for a link or a pipe since it was looked at
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let open = options.open(&at).map_err(|_| Unread::Unreadable)?;
    let inside = match (std::fs::canonicalize(root), std::fs::canonicalize(&at)) {
        (Ok(base), Ok(real)) => real.starts_with(base),
        _ => false,
    };
    if !inside || !open.metadata().is_ok_and(|m| m.is_file()) {
        return Err(Unread::Unreadable);
    }
    let mut bytes = vec![];
    open.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unread::Unreadable)?;
    if bytes.len() as u64 > max {
        return Err(Unread::TooLong);
    }
    Ok(Some(bytes))
}

/// The part that a heading names. The whole heading has to, so that "Test plan" or "API users" is none.
fn named(heading: &str) -> Option<Part> {
    static R: OnceLock<[Regex; 5]> = OnceLock::new();
    let all = R.get_or_init(|| {
        let the = r"(?:(?:the|our) )?";
        [
            format!(r"{the}(?:(?:target|primary|main|intended) )?(?:users?|audience|customers?|personas?)|who (?:it is|it['’]s|is it|this is|is this) for"),
            format!(r"{the}(?:user )?(?:problem|pain)(?: statement| points?| to solve)?"),
            format!(r"{the}(?:evidence|proof)(?: so far)?"),
            format!(r"{the}(?:(?:riskiest|biggest|key|main) )?assumptions?"),
            format!(r"{the}(?:cheapest|smallest|quickest) (?:way to (?:try|test)(?: (?:it|this))?|test|experiment|try)|how (?:to|we(?: will)?) (?:try|test) (?:it|this)|experiment"),
        ]
        .map(|r| Regex::new(&format!("^(?:{r})$")).unwrap())
    });
    // "## 2. **Problem**:"
    let h = heading.replace("**", "").replace("__", "").to_lowercase();
    let h = h
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    PARTS
        .into_iter()
        .zip(all)
        .find(|(_, r)| r.is_match(h))
        .map(|(p, _)| p)
}

/// A heading that begins with `#`, with up to three spaces before it.
fn heading(line: &str) -> Option<&str> {
    let l = line.trim_start_matches(' ');
    (line.len() - l.len() <= 3 && is_heading(l)).then_some(l)
}

/// A line without its links and bold marks. Backticks and underscores stay: `__init__.py` is a name.
fn words(line: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    // a code span is matched first, so that "`**kwargs`" is left alone
    let marks = R.get_or_init(|| {
        let span = "`[^`]*`";
        let edge = format!(r"(?:{span}|[^`\s])");
        Regex::new(&format!(
            r"({span})|\*\*({edge}(?:(?:{span}|[^`])*?{edge})??)\*\*"
        ))
        .unwrap()
    });
    let linked = crate::parse::labels(line);
    let bare = marks.replace_all(&linked, "$1$2");
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a `#` heading. "C#" keeps its sign: marks that close a heading stand apart.
fn title(line: &str) -> &str {
    let l = line.trim_start_matches('#').trim();
    let open = l.trim_end_matches('#');
    let l = match open.is_empty() || open.ends_with([' ', '\t']) {
        true => open,
        false => l,
    };
    l.trim_end_matches([':', ' ', '\t'])
}

/// Whether a line is the one below a table's header. One dash is enough for a column.
fn is_delimiter(line: &str) -> bool {
    let cells = split_row(line);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let dashes = c.trim().trim_start_matches(':').trim_end_matches(':');
            !dashes.is_empty() && dashes.chars().all(|c| c == '-')
        })
}

/// Whether `next` underlines `line`, which makes a heading of it. Below a list, a quote, a table or an indented line it is a rule.
fn is_underlined(line: &str, next: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let other = R.get_or_init(|| Regex::new(r"^(?:\s|>|\||(?:[-*+]|\d+[.)])\s)").unwrap());
    let rule = next.len() > 1 && (next.chars().all(|c| c == '=') || next.chars().all(|c| c == '-'));
    rule && !other.is_match(line) && !line.trim().chars().all(|c| c == '-' || c == '=')
}

/// For each line, whether its paragraph began in a list or a quote: a line without a mark goes on with it, so a rule below is a rule.
fn in_list_or_quote(lines: &[(u32, String)]) -> Vec<bool> {
    static R: OnceLock<[Regex; 2]> = OnceLock::new();
    let [mark, empty] = R.get_or_init(|| {
        [
            r"^\s*(?:>|(?:[-*+]|\d+[.)])\s)",
            // nothing, or a mark with nothing behind it, ends a paragraph
            r"^\s*(?:>[>\s]*|[-*+]|\d+[.)])?\s*$",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let (mut inside, mut last) = (false, 0);
    lines
        .iter()
        .map(|(number, l)| {
            let apart = *number != last + 1;
            last = *number;
            let ends = heading(l).is_some() || empty.is_match(l) || is_break(l.trim_start());
            inside = !ends && (mark.is_match(l) || (inside && !apart));
            inside
        })
        .collect()
}

/// Whether a line of text says something: "- TBD.", "> _TBD_" and an empty box do not.
fn says(line: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let mark = R.get_or_init(|| {
        Regex::new(r"^(?:>\s*)*(?:(?:[-*+]|\d+[.)])(?:\s+|$))?(?:>\s*)*(?:\[[ xX]?\])?(?:\s*>)*")
            .unwrap()
    });
    said(
        mark.replace(line, "")
            .trim_matches([' ', '.', '*', '_', '~']),
    )
    .is_some()
}

/// The five parts of a discovery file. A section goes on to the next heading of the same or a higher level; a heading below it that names
/// another part is left to that one. Only headings that begin with `#` are read. Code blocks and comments are not read. Of two headings for one part, the first that has text counts.
fn parse(md: &str) -> Vec<Entry> {
    let mut lines = shown(md.trim_start_matches('\u{feff}'));
    lines.drain(..front_matter(&lines));
    // (index, level, part) of every heading
    let heads: Vec<(usize, usize, Option<Part>)> = lines
        .iter()
        .enumerate()
        .filter_map(|(at, (_, l))| Some((at, heading(l)?)))
        .filter_map(|(at, l)| {
            let level = l.chars().take_while(|c| *c == '#').count();
            // "#draft" is a tag
            l[level..]
                .starts_with([' ', '\t'])
                .then(|| (at, level, named(&plain(&l[level..]))))
        })
        .collect();
    let marked = in_list_or_quote(&lines);
    let body = |n: usize, part: Part| -> (Option<String>, bool) {
        let (start, level, _) = heads[n];
        let mut below = heads[n + 1..].iter().peekable();
        let (mut out, mut left, mut cut, mut any) = (vec![], MAX_TEXT, false, false);
        let mut skipped: Option<usize> = None;
        let mut blank = false;
        for (at, (_, l)) in lines.iter().enumerate().skip(start + 1) {
            let head = below.next_if(|h| h.0 == at);
            if let Some((_, other, names)) = head {
                if *other <= level {
                    break;
                }
                if skipped.is_none_or(|level| *other <= level) {
                    skipped = names.is_some_and(|p| p != part).then_some(*other);
                }
            }
            if skipped.is_some() {
                continue;
            }
            if l.trim().is_empty() {
                // one between two lines of text keeps paragraphs apart
                blank = !out.is_empty();
                continue;
            }
            // not the next one seen: a code block can stand between
            let next = lines
                .get(at + 1)
                .filter(|(n, _)| *n == lines[at].0 + 1)
                .map_or("", |(_, l)| l.trim());
            // a heading that is underlined ends the part too
            if head.is_none() && is_underlined(l, next) && !marked[at] {
                break;
            }
            // rules and the line below a table's header say nothing
            if l.chars().all(|c| c.is_whitespace() || "|-:=*_".contains(c)) {
                continue;
            }
            // a sub-heading that is not filled in
            if l.trim().chars().all(|c| c == '#') {
                continue;
            }
            let header = l.contains('|') && next.contains('|') && is_delimiter(next);
            let l: String = l.chars().filter(|c| !unseen(*c)).collect();
            let l = match head {
                Some(_) => format!("{}:", words(title(l.trim_start()))),
                None => {
                    // the indent tells a point below another one
                    let indent: String = l
                        .chars()
                        .take_while(|c| c.is_whitespace())
                        .take(MAX_INDENT)
                        .collect();
                    let text = words(&l);
                    // the names of a table's columns are no answer
                    any |= !header && says(&text);
                    indent + &text
                }
            };
            // the line breaks count too
            let gap = usize::from(!out.is_empty()) + usize::from(blank);
            if left <= gap {
                cut = true;
                break;
            }
            let kept: String = l.chars().take(left - gap).collect();
            cut |= kept.len() < l.len();
            left -= gap + kept.chars().count();
            if std::mem::take(&mut blank) {
                out.push(String::new());
            }
            out.push(kept);
        }
        match any {
            true => (Some(out.join("\n")), cut),
            false => (None, false),
        }
    };
    PARTS
        .into_iter()
        .map(|part| {
            let mut entry = Entry {
                part,
                text: None,
                cut: false,
                line: None,
            };
            for (n, (at, ..)) in heads.iter().enumerate().filter(|(_, h)| h.2 == Some(part)) {
                let (text, cut) = body(n, part);
                if entry.line.is_none() || text.is_some() {
                    (entry.line, entry.text, entry.cut) = (Some(lines[*at].0), text, cut);
                }
                if entry.text.is_some() {
                    break;
                }
            }
            entry
        })
        .collect()
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
