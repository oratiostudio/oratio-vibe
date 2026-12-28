//! What the headings of a design document cover, and the text below them. Readiness asks whether a part is there, the project brief
//! (`brief`) reads it: both go by the rules here.

use regex::Regex;
use std::ops::RangeInclusive;
use std::sync::OnceLock;

/// Lines after an unclosed `<!--` in which its end is looked for.
const COMMENT_LINES: usize = 50;
/// Of a section, how much is read (in characters).
const MAX_SECTION: usize = 8000;

/// What a design document should say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Purpose,
    Users,
    NotFor,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::Purpose, Part::Users, Part::NotFor];

    /// In fixed words.
    pub fn words(self) -> &'static str {
        match self {
            Part::Purpose => "what it is for",
            Part::Users => "who uses it",
            Part::NotFor => "what it will not do",
        }
    }
}

const NO: &str = r"(?:will not|won['’]t|does not|doesn['’]t|do not|don['’]t|is not|isn['’]t)";

/// The parts that a heading, in lower case, is about.
fn covers(heading: &str) -> Vec<Part> {
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let [not, case, purpose, who] = R.get_or_init(|| {
        let no = NO;
        let start = r"^#+[\s\d.):-]*";
        [
            &format!(
                r"\bnon[- ]?goals?\b|\b(?:out of|not in) scope\b|{start}(?:known )?limit(?:s|ations)\W*$|\bwhat (?:the )?(?:[\w-]+ ){{1,2}}{no}\b|{start}(?:it|this|we) {no}\b|{start}(?:will not|won['’]t|not) do(?:ing)?\b"
            ),
            // "When sync does not start" is about a fault
            r"\b(?:when|if)\b",
            r"\bgoals?\b|\bpurpose\b|\bwhat (it is|it's|it does|this is)\b|\bwhy\b|\boverview\b|\bproblem\b|\bvision\b|\bsummary\b|\babout\b|\bintroduction\b",
            // not "User interface" or "Users table"
            r"\bwho\b|\busers?\W*$|\busers? (?:and|or)\b|\baudience\b|\bcustomers?\W*$|\bpersonas?\b",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    // "Non-goals" alone does not say what the goals are
    let rest = not.replace_all(heading, " ");
    let is = |part: &Part| match part {
        Part::Purpose => purpose.is_match(&rest),
        Part::Users => who.is_match(&rest),
        Part::NotFor => not.is_match(heading) && !case.is_match(heading),
    };
    Part::ALL.into_iter().filter(is).collect()
}

/// Whether the text below a heading, in lower case, can stand for the part: 0 when the heading names it, 1 when it is a more general one
/// that stands alone ("Overview"), `None` when it can be about something else ("Architecture overview", "Who reviews a release",
/// "Limits").
fn rank(heading: &str, part: Part) -> Option<u8> {
    static R: OnceLock<[Regex; 8]> = OnceLock::new();
    let [purpose, general, users, who, not, not_who, of_a_part, of_all] = R.get_or_init(|| {
        let own = r"(?:(?:the|our|a|an|this|product|project|app|main|target|primary|intended) )*";
        let more = r"(?: ?(?:and|or|&|/|,) ?.*)?$";
        let no = NO;
        [
            &format!(r"^{own}(?:purpose|vision|mission|what (?:it is|it['’]s|it does|this is)(?: for| about)?){more}"),
            &format!(r"^{own}(?:overview|summary|introduction|goals?|problem(?: statement)?|why(?: this(?: (?:app|project|product|tool))?| (?:it|we|this(?: \w+)?) (?:exists?|matters?|built|build|made|make|is needed)\b.*)?|about(?: (?:it|this|the (?:app|project|product)))?){more}"),
            &format!(r"^{own}(?:users?|audience|customers?|personas?){more}"),
            r"^who (?:it is|it['’]s|is it|this is|is this|it serves|uses|will use|(?:\w+ ){1,3}is for)\b.*",
            &format!(r"\bnon[- ]?goals?\b|\b(?:out of|not in) scope\b|^(?:(?:it|this|we) )?(?:{no}|not) (?:do|doing|be)\b|^(?:it|this|we) (?:will not|won['’]t)\b|^what (?:it|this|we|{own}) ?{no}\b|^what .*\b(?:will not|won['’]t)\b"),
            r"\bnot\b|n['’]t\b",
            // of a part of the product, not of all of it
            &format!(r"\b(?:goals?|scope) (?:of|in) |^what (?:the|an?) (?:[^ ]+ )+?{no}\b"),
            &format!(r"^what {own}{no}\b"),
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let h = heading
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    // "App: an overview"
    let whole = h;
    let h = h.rsplit_once(": ").map_or(h, |(_, last)| last.trim());
    match part {
        Part::Purpose if purpose.is_match(h) => Some(0),
        Part::Purpose => general.is_match(h).then_some(1),
        Part::Users if users.is_match(h) => Some(0),
        Part::Users => (who.is_match(h) && !not_who.is_match(h)).then_some(0),
        // "Out of scope: payments" says it before the colon
        Part::NotFor => [whole, h]
            .iter()
            .any(|h| not.is_match(h) && (of_all.is_match(h) || !of_a_part.is_match(h)))
            .then_some(0),
    }
}

/// Columns of white space, a tab counted as 4.
fn width(space: &str) -> usize {
    space.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// Whether a line without its indent is a rule across the page, such as "* * *".
pub(crate) fn is_break(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let Some(first @ ('-' | '*' | '_')) = marks.next() else {
        return false;
    };
    let mut more = 0;
    marks.all(|c| {
        more += 1;
        c == first
    }) && more >= 2
}

/// The length of the list marker, with its space, that `line` starts with.
fn list_mark(line: &str) -> Option<usize> {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?:[-*+]|\d{1,9}[.)])(?:[ \t]+|$)").unwrap())
        .find(line)
        .map(|m| m.end())
}

/// The lines of a Markdown text that a reader sees, with their numbers: without code blocks and comments.
pub(crate) fn shown(md: &str) -> Vec<(u32, String)> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = vec![];
    // of the fence that opened the code block: its mark, length and indent, and the column of the list item it is in, or 0
    let mut fence: Option<(char, usize, usize, usize)> = None;
    let mut comment = false;
    // the column at which the text of the last list item starts
    let mut list: Option<usize> = None;
    let mut blank = false;
    for (n, line) in lines.iter().enumerate() {
        if !comment {
            let mut t = line.trim_start();
            let mut indent = width(&line[..line.len() - t.len()]);
            // a block in a list item ends with the item, closed or not
            if fence.is_some_and(|(.., column)| !t.is_empty() && indent < column) {
                fence = None;
            }
            // 4 columns further in than the text around it are literal code
            let code = |list: Option<usize>| list.unwrap_or(0) + 4;
            if fence.is_none() && !t.is_empty() {
                let mut item = false;
                // "- ```" opens a block within the item, and so does "- - ```"
                while let Some(n) = list_mark(t).filter(|_| indent < code(list) && !is_break(t)) {
                    item = true;
                    indent += n;
                    list = Some(indent);
                    t = &t[n..];
                }
                let ends = blank || is_heading(t) || t.starts_with('>') || is_break(t);
                if !item && ends && list.is_some_and(|column| indent < column) {
                    list = None;
                }
            }
            blank = t.is_empty();
            let mark = ['`', '~'].into_iter().find_map(|c| {
                let n = t.chars().take_while(|x| *x == c).count();
                // "```npm i``` fails" is inline code, not a fence
                (n >= 3 && (c == '~' || !t[n..].contains('`'))).then_some((c, n))
            });
            // one that neither opens nor closes is text
            let mark = mark.filter(|_| match fence {
                Some((.., open, _)) => indent <= open + 3,
                None => indent < code(list),
            });
            match (fence, mark) {
                // a shorter one, or one with a word behind it, is part of the block
                (Some((open, least, ..)), Some((c, n)))
                    if c == open && n >= least && t[n..].trim().is_empty() =>
                {
                    fence = None
                }
                (None, Some((c, n))) => {
                    list = list.filter(|column| indent >= *column);
                    fence = Some((c, n, indent, list.unwrap_or(0)));
                }
                _ => {}
            }
            if fence.is_some() || mark.is_some() {
                continue;
            }
        }
        let (mut rest, mut seen) = (*line, String::new());
        loop {
            if comment {
                let Some(end) = rest.find("-->") else { break };
                rest = &rest[end + 3..];
                comment = false;
            }
            let Some(at) = rest.find("<!--") else {
                seen.push_str(rest);
                break;
            };
            seen.push_str(&rest[..at]);
            let after = &rest[at + 4..];
            // one that starts a line hides all up to its end; within a line it is text unless it ends in the same paragraph
            comment = seen.trim().is_empty()
                || after.contains("-->")
                || lines[n + 1..]
                    .iter()
                    .take(COMMENT_LINES)
                    .take_while(|l| !l.trim().is_empty())
                    .any(|l| l.contains("-->"));
            if !comment {
                seen.push_str(&rest[at..]);
                break;
            }
            rest = after;
        }
        out.push((n as u32 + 1, seen));
    }
    out
}

/// "#12 is why" is a line of text that begins with a number.
pub(crate) fn is_heading(line: &str) -> bool {
    let after = line.trim_start_matches('#').chars().next();
    line.starts_with('#') && !after.is_some_and(|c| c.is_ascii_digit())
}

/// Whether a reader sees the same outside these lines (from the first, up to the last, counted from 1), and no heading inside them.
pub(crate) fn same_around(
    before: (&str, RangeInclusive<u32>),
    after: (&str, RangeInclusive<u32>),
) -> bool {
    let around = |(md, at): &(&str, RangeInclusive<u32>)| -> Vec<String> {
        let lines = shown(md).into_iter();
        lines
            .filter(|(n, _)| !at.contains(n))
            .map(|(_, l)| l)
            .collect()
    };
    let heads = |(md, at): &(&str, RangeInclusive<u32>)| {
        shown(md)
            .iter()
            .any(|(n, l)| at.contains(n) && is_heading(l))
    };
    around(&before) == around(&after) && !heads(&before) && !heads(&after)
}

/// What no heading of the document covers.
pub(crate) fn uncovered(md: &str) -> Vec<Part> {
    let have: Vec<Part> = shown(md)
        .iter()
        .filter(|(_, l)| is_heading(l))
        .flat_map(|(_, l)| covers(&l.to_lowercase()))
        .collect();
    let mut out = Part::ALL.to_vec();
    out.retain(|p| !have.contains(p));
    out
}

/// Whether the text has entries of its own: a heading below its title, a list or a row of a table.
pub(crate) fn has_entries(md: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let entry = R.get_or_init(|| Regex::new(r"^(?:##+\s*\w|\s*(?:[-*+]|\d+[.)])\s+\S)").unwrap());
    let mut table = false;
    shown(md).iter().any(|(_, l)| {
        let cells = crate::parse::split_row(l);
        let row = table && l.contains('|') && cells.iter().any(|c| !c.is_empty());
        table = l.contains('|') && (table || crate::parse::is_separator(&cells));
        row || entry.is_match(l)
    })
}

/// The text below one heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    /// Of the heading.
    pub line: u32,
    /// How many lines the document has up to the end of the section.
    pub end: u32,
    /// Lines with something in them, as they are written, up to a limit.
    pub text: String,
    pub cut: bool,
}

/// Whether other headings below this one, in lower case, are still about the whole product.
fn is_neutral(heading: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let what = "(?:product|project|app|background|context|basics|scope|requirements|definition|description|brief|spec(?:ification)?|summary|executive)";
        Regex::new(&format!(r"^#+[\s\d.):-]*(?:(?:the|our|this) )?{what}(?: {what})*\W*$")).unwrap()
    })
    .is_match(heading)
}

/// Whether a heading, in lower case, is about the document and can stand before its title.
fn is_front(heading: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^#+\s*(?:(?:table of )?contents|toc|index|status|metadata|(?:document |revision )?history|change ?log|authors?)\W*$").unwrap()
    })
    .is_match(heading)
}

/// How many lines at the start are fields between two rules, which are no text. A rule alone is none.
pub(crate) fn front_matter(lines: &[(u32, String)]) -> usize {
    static R: OnceLock<Regex> = OnceLock::new();
    let field = R.get_or_init(|| Regex::new(r"^[\w-]+\s*:").unwrap());
    let rule = |(_, l): &(u32, String)| l.trim() == "---";
    match lines {
        [first, second, rest @ ..] if first.0 == 1 && rule(first) && field.is_match(&second.1) => {
            rest.iter().position(rule).map_or(0, |end| end + 3)
        }
        _ => 0,
    }
}

/// Whether a line of text is underlined, which makes it a heading that is not read here.
fn has_underlined(lines: &[(u32, String)]) -> bool {
    let rule = |l: &str| {
        let l = l.trim();
        l.len() > 1 && (l.chars().all(|c| c == '=') || l.chars().all(|c| c == '-'))
    };
    lines.windows(2).any(|w| {
        let above = w[0].1.trim();
        // the lines of a table and of a list are none
        w[0].0 + 1 == w[1].0
            && rule(&w[1].1)
            && !(above.is_empty() || rule(above) || is_heading(above))
            && !above.contains('|')
    })
}

/// What a design document says of each part, in the order of [`Part::ALL`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Read {
    pub sections: [Option<Section>; 3],
    /// Without a section, and it cannot be told whether the document says it: the heading can be about something else, or there is text
    /// and no heading that is known here.
    pub unclear: Vec<Part>,
}

/// The text below the heading that names each part best and has any: the one with the clearest words, then the highest one. A section goes
/// on to the next heading of the same or a higher level. A heading below it that names another part is left out with its text, and the
/// section says so. A heading below one about something else, such as a feature, is about that, not about the product.
pub(crate) fn read(md: &str) -> Read {
    let mut lines = shown(md);
    lines.drain(..front_matter(&lines));
    struct Head {
        at: usize,
        level: usize,
        about: Vec<(Part, u8)>,
    }
    let marked: Vec<(usize, usize, String)> = lines
        .iter()
        .enumerate()
        .filter(|(_, (_, l))| is_heading(l))
        .map(|(at, (_, l))| {
            let level = l.chars().take_while(|c| *c == '#').count();
            (at, level, l.to_lowercase())
        })
        // "#draft #shop" is a line of tags
        .filter(|(_, level, l)| l[*level..].starts_with([' ', '\t']) || !covers(l).is_empty())
        .collect();
    // what the document is called: its first heading, if that is of the highest level there is or the only one of its own
    let first = marked.iter().position(|(_, _, l)| !is_front(l));
    let named = first.filter(|n| {
        let level = marked[*n].1;
        level == 1 || marked[n + 1..].iter().all(|(_, other, _)| *other > level)
    });
    let name = named.map(|n| marked[n].2.trim_matches(['#', ' ']).to_string());
    let mut heads: Vec<Head> = vec![];
    let mut loose: Vec<Part> = vec![];
    let mut covered = false;
    // the headings that the one at hand is below, and whether each is about the product
    let mut above: Vec<(usize, bool)> = vec![];
    for (n, (at, level, l)) in marked.iter().enumerate() {
        while above.last().is_some_and(|(up, _)| up >= level) {
            above.pop();
        }
        let ours = above.iter().all(|(_, ours)| *ours);
        let mut about = vec![];
        for part in covers(l) {
            covered = true;
            match rank(l, part) {
                Some(r) if ours => about.push((part, r)),
                _ => loose.push(part),
            }
        }
        above.push((
            *level,
            Some(n) == named
                || !about.is_empty()
                || is_neutral(l)
                || name.as_deref() == Some(l.trim_matches(['#', ' '])),
        ));
        heads.push(Head {
            at: *at,
            level: *level,
            about,
        });
    }
    // the title of a document says "overview" of everything below it, so a heading of its own comes first
    let title = named.filter(|n| {
        let top = |(k, h): &(usize, &Head)| h.level == 1 && k >= n;
        heads.iter().enumerate().filter(top).count() == 1 && heads[*n].level == 1
    });
    let body = |n: usize, part: Part| -> Option<Section> {
        let h = &heads[n];
        let other = |x: &Head| !x.about.is_empty() && x.about.iter().all(|(p, _)| *p != part);
        // of a title, what stands before the first heading: the rest is the document
        let ends = |x: &&Head| x.level <= h.level || (title == Some(n));
        let end = heads[n + 1..].iter().find(ends);
        // what a title says goes on below the heading that ends it
        let mut cut = end.is_some_and(|x| x.level > h.level);
        let end = end.map_or(lines.len(), |x| x.at);
        let (mut text, mut left) = (String::new(), MAX_SECTION);
        let mut below = heads[n + 1..].iter().peekable();
        let mut skipped: Option<usize> = None;
        for (at, (_, l)) in lines.iter().enumerate().take(end).skip(h.at + 1) {
            if let Some(x) = below.next_if(|x| x.at == at) {
                if skipped.is_none_or(|level| x.level <= level) {
                    skipped = other(x).then_some(x.level);
                }
            }
            if skipped.is_some() {
                cut = true;
                continue;
            }
            // rules and the line below a table's header say nothing
            if l.chars().all(|c| c.is_whitespace() || "|-:=*_".contains(c)) {
                continue;
            }
            if left == 0 {
                cut = true;
                break;
            }
            let l = match is_heading(l) {
                true => format!("{}:", l.trim_matches(['#', ' ', '\t', ':'])),
                false => l.trim().to_string(),
            };
            let kept: String = l.chars().take(left).collect();
            cut |= kept.len() < l.len();
            left -= kept.chars().count();
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&kept);
        }
        // a heading alone says nothing
        crate::goals::said(&text)?;
        Some(Section {
            line: lines[h.at].0,
            end: match lines.get(end) {
                Some((next, _)) => next - 1,
                None => md.lines().count() as u32,
            },
            text,
            cut,
        })
    };
    let sections = Part::ALL.map(|part| {
        let mut order: Vec<(bool, u8, usize, usize)> = heads
            .iter()
            .enumerate()
            .flat_map(|(n, h)| h.about.iter().map(move |(p, r)| (n, *p, *r)))
            .filter(|(_, p, _)| *p == part)
            .map(|(n, _, r)| (title == Some(n), r, heads[n].level, n))
            .collect();
        order.sort();
        order.iter().find_map(|(.., n)| body(*n, part))
    });
    if let Some(h) = title.map(|n| &heads[n]).filter(|_| heads.len() > 1) {
        // a title about it with nothing between it and the next heading
        loose.extend(h.about.iter().map(|(p, _)| *p));
    }
    let text = |(_, l): &(u32, String)| !is_heading(l) && crate::goals::said(l).is_some();
    let unknown = has_underlined(&lines) || (!covered && lines.iter().any(text));
    // what stands before the first heading below the title often says what it is for
    let (from, next) = named.map_or((0, 0), |n| (heads[n].at + 1, n + 1));
    let to = heads.get(next).map_or(lines.len(), |h| h.at);
    let other = named.is_some_and(|n| !heads[n].about.is_empty());
    if !other && lines[from..to].iter().any(text) {
        loose.push(Part::Purpose);
    }
    let mut unclear = Part::ALL.to_vec();
    unclear.retain(|p| sections[*p as usize].is_none() && (unknown || loose.contains(p)));
    Read { sections, unclear }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(md: &str) -> [Option<(u32, String)>; 3] {
        read(md).sections.map(|s| s.map(|s| (s.line, s.text)))
    }
    fn some(line: u32, text: &str) -> Option<(u32, String)> {
        Some((line, text.into()))
    }

    #[test]
    fn each_part_is_the_text_below_its_heading() {
        let md = "# App: an overview\n\nStatus: draft\n\n## 1. What it is for\n\nTrack **llamas**.\n### Why now\nThey ran.\n\n## Who uses it\nFarmers\n## Non-goals\n- No cats\n- No dogs\n\n## Design\nNot this\n";
        assert_eq!(
            texts(md),
            [
                some(5, "Track **llamas**.\nWhy now:\nThey ran."),
                some(11, "Farmers"),
                some(13, "- No cats\n- No dogs"),
            ]
        );
        assert!(uncovered(md).is_empty());
    }

    #[test]
    fn a_title_counts_only_when_nothing_else_does_and_stops_at_another_part() {
        let md = "# About the app\nTracks llamas.\n## Users\nFarmers\n";
        assert_eq!(
            texts(md),
            [some(1, "Tracks llamas."), some(3, "Farmers"), None]
        );
        // several of the highest level: the first is no title
        let md = "# Purpose\nOne\n# Search\n## Goals of search\nTwo\n";
        assert_eq!(texts(md)[0], some(1, "One"));
    }

    #[test]
    fn a_heading_that_names_the_part_comes_before_a_general_one_and_a_loose_one_is_not_taken() {
        let md = "# App\n## Architecture overview\nA shell\n## Overview\nParts\n## Purpose\nTrack llamas\n## Who reviews a release\nBob\n## Who it is not for\nCats\n";
        assert_eq!(texts(md), [some(6, "Track llamas"), None, None]);
        assert_eq!(uncovered(md), [Part::NotFor]);
        assert_eq!(read(md).unclear, [Part::Users]);
        assert!(read("## Users\nTBD\n").unclear.is_empty());
        let first = |h: &str, n: usize| texts(&format!("# App\n{h}\nx\n"))[n].is_some();
        for h in [
            "## 1. Goals",
            "## Why this app?",
            "## Why it exists",
            "## Product vision",
            "## What it is for, and what it will not do",
            "## About the project",
            "## Overview",
        ] {
            assert!(first(h, 0), "{h}");
        }
        for h in [
            "## Who it is for",
            "## Who uses it",
            "## Who the app is for",
            "## Target audience",
            "## Users and roles",
        ] {
            assert!(first(h, 1), "{h}");
        }
        for h in [
            "## API overview",
            "## Goals of search",
            "## Why Rust",
            "## Why we chose Postgres",
            "## What it is built with",
            "## Who the maintainer is",
        ] {
            assert!(!first(h, 0) && !first(h, 1), "{h}");
        }
    }

    #[test]
    fn a_heading_below_one_about_something_else_is_not_the_products() {
        let md = "# Shop: an overview\nSells used books.\n## Payment service\n### Overview\nTalks to Stripe.\n### Users\nCashiers\n";
        assert_eq!(texts(md), [some(1, "Sells used books."), None, None]);
        assert_eq!(read(md).unclear, [Part::Users]);
        let md = "# Shop\n## Payment service\n### Goals\nTalk to Stripe.\n";
        assert_eq!(texts(md)[0], None);
        assert_eq!(read(md).unclear, [Part::Purpose]);
        // the title says it, and the text is somewhere below
        let md = "# Shop: an overview\n## Payment service\nTalks to Stripe.\n";
        assert_eq!(
            (&texts(md)[0], &read(md).unclear[..]),
            (&None, &[Part::Purpose][..])
        );
        // below the product, or a part of its own, it still counts
        for up in [
            "# Shop",
            "# Shop\n## The product",
            "# Shop\n## Goals\nSell",
            "## Shop",
        ] {
            let md = format!("{up}\n### Users\nReaders\n");
            assert_eq!(texts(&md)[1].as_ref().unwrap().1, "Readers", "{up}");
        }
        let md = "# Shop\n## The product\n### Purpose\nLow\n## Overview\nHigh\n";
        assert_eq!(texts(md)[0], some(3, "Low"));
        // of two that are as clear, the highest
        let md = "# Shop\n## The product\n### Purpose\nLow\n## Vision\nHigh\n";
        assert_eq!(texts(md)[0], some(5, "High"));
        // several of the highest level: what stands below the first is still the product
        assert_eq!(
            texts("# Shop\n## Purpose\nSell\n# Annex\nx\n")[0],
            some(2, "Sell")
        );
    }

    #[test]
    fn the_title_is_found_after_other_lines_and_groups_do_not_hide_a_part() {
        for top in [
            "# Table of contents\n- a\n# Shop\n",
            "## Status\nDraft\n# Shop\n",
            "# Shop\n#product #draft\n",
            "---\n# Shop\n",
            "---\ntitle: x\n---\n# Shop\n",
            "# Shop\n## Product requirements\n#",
            "# Shop\n## Requirements\n#",
            "# Annex\nx\n# Annex\n",
        ] {
            let deep = if top.ends_with('#') { "###" } else { "##" };
            let top = top.trim_end_matches('#');
            let md = format!("{top}{deep} Purpose\nSell\n{deep} Users\nReaders\n");
            let [purpose, users, _] = texts(&md);
            assert_eq!(purpose.unwrap().1, "Sell", "{md}");
            assert_eq!(users.unwrap().1, "Readers", "{md}");
        }
    }

    #[test]
    fn a_title_that_goes_on_below_a_heading_says_so() {
        let md = "# What it is for\nTwo things:\n## Selling\nUsed books\n";
        let [Some(s), ..] = read(md).sections else {
            panic!()
        };
        assert!(s.cut && s.text == "Two things:");
        let [Some(s), ..] = read("# What it is for\nSell\n").sections else {
            panic!()
        };
        assert!(!s.cut);
    }

    #[test]
    fn text_below_the_title_may_say_what_it_is_for() {
        let r = read("# Shop\nSells used books.\n## Users\nReaders\n");
        assert_eq!(r.unclear, [Part::Purpose]);
        let r = read("# Shop\n## Users\nReaders\n## Design\nx\n");
        assert!(r.unclear.is_empty());
    }

    #[test]
    fn a_limit_or_a_fault_is_not_what_the_product_will_not_do() {
        for h in [
            "## API\n### Limits",
            "## Limits",
            "## Known limitations",
            "## It does not start",
            "## What the parser does not handle",
            "## Non-goals of search",
            "## What the parser will not do",
        ] {
            let md = format!("# App\n{h}\n100 requests per minute\n");
            let r = read(&md);
            assert!(r.sections[2].is_none(), "{h}");
            assert!(r.unclear.contains(&Part::NotFor), "{h}");
        }
        for h in [
            "## Non-goals",
            "## 4. Non-goals (for now)",
            "## Goals and non-goals",
            "## Out of scope",
            "## Out of scope for v1",
            "## What it will not do",
            "## What the app won't do",
            "## What it is not",
            "## What it does not do",
            "## We will not",
            "## Will not do",
            "## Not doing",
            "## What we will not build",
            "## Explicit non-goals",
            "## What is out of scope",
            "## What Acme Shop will not do",
            "## Non-goals for the MVP",
            "## Out of scope: payments",
        ] {
            let md = format!("# App\n{h}\nNo ads\n");
            assert!(read(&md).sections[2].is_some(), "{h}");
        }
    }

    #[test]
    fn text_without_a_known_heading_is_not_told_apart_from_a_part() {
        for md in [
            "Shop sells used books to readers.\n",
            "# Shop\nSells used books.\n",
            "Purpose\n-------\nSell used books.\n",
            "# Shop\n## Purpose of it\nx\n\nUsers\n=====\nReaders\n",
        ] {
            assert_eq!(read(md).unclear, Part::ALL, "{md}");
        }
        for md in [
            "",
            "# Shop\n",
            "# Shop\nTBD\n",
            "---\ntitle: Shop\n---\n# Shop\n",
        ] {
            assert!(read(md).unclear.is_empty(), "{md}");
        }
        // a rule after an empty line and a table are no underlined headings
        let md = "## Purpose\nSell\n\n---\n| a |\n|---|\n| b |\n";
        assert!(read(md).unclear.is_empty());
    }

    #[test]
    fn a_part_within_another_is_left_out_and_what_follows_it_is_kept() {
        let md = "## What it will not do\n### Hosting\nNo servers\n### Why\nWe are few\n#### More\nStill\n### Billing\nNo payments\n## Next\nx\n";
        let [_, _, Some(s)] = read(md).sections else {
            panic!()
        };
        assert_eq!(s.text, "Hosting:\nNo servers\nBilling:\nNo payments");
        assert!(s.cut);
    }

    #[test]
    fn entries_are_headings_below_the_title_or_lists() {
        assert!(has_entries("# Decisions\n## D1: Which?\nText\n"));
        assert!(has_entries("1. Which?\n") && has_entries("- a\n"));
        assert!(has_entries(
            "| Hazard | Owner |\n|---|---|\n| Fire | Bob |\n"
        ));
        assert!(!has_entries(
            "# Risks\n\nWhat could go wrong.\n\n| ID | Risk |\n|---|---|\n<!--\n- a\n-->\n"
        ));
    }

    #[test]
    fn a_code_block_ends_only_at_a_fence_like_the_one_that_opened_it() {
        for inner in ["```", "````text", "~~~~"] {
            let md = format!("````md\n{inner}\n## Purpose\nSample\n````\n## Users\nReaders\n");
            assert_eq!(texts(&md), [None, some(6, "Readers"), None], "{inner}");
        }
    }

    #[test]
    fn inline_code_at_the_start_of_a_line_opens_no_block() {
        let md = "## Purpose\n```npm i``` fails.\n## Users\nReaders\n";
        assert_eq!(texts(md)[1], some(3, "Readers"));
    }

    #[test]
    fn a_fence_on_a_list_item_opens_a_block_that_its_closing_fence_ends() {
        // the block's lines stand where the item's text starts
        for (open, column) in [("- ```", 2), ("1. ```bash", 3), ("* - ~~~", 4)] {
            let close = if open.ends_with('~') { "~~~" } else { "```" };
            let at = " ".repeat(column);
            let md = format!("{open}\n{at}## Users\n{at}hidden\n{at}{close}\n## Purpose\nSell\n");
            assert_eq!(texts(&md), [some(5, "Sell"), None, None], "{open}");
        }
    }

    #[test]
    fn a_fence_indented_four_spaces_is_code_unless_a_list_reaches_there() {
        for md in [
            "x\n\n    ```\n## Purpose\nSell\n",
            "- a\n\nText.\n\n    ```\n## Purpose\nSell\n",
            "```\n    ```\n## Users\nhidden\n```\n## Purpose\nSell\n",
        ] {
            assert_eq!(texts(md)[0].as_ref().unwrap().1, "Sell", "{md}");
            assert_eq!(texts(md)[1], None, "{md}");
        }
        let md = "- a\n  - b\n\n    ```\n    ## Users\n    hidden\n    ```\n## Purpose\nSell\n";
        assert_eq!(texts(md), [some(8, "Sell"), None, None]);
    }

    #[test]
    fn a_block_in_a_list_item_that_is_not_closed_ends_with_the_item() {
        for item in ["- ``` broke it", "- ~~~old~~~", "- a\n\n  ```"] {
            let md = format!("{item}\n## Purpose\nSell\n```\n## Users\nhidden\n```\n");
            assert_eq!(texts(&md)[0].as_ref().unwrap().1, "Sell", "{item}");
            assert_eq!(texts(&md)[1], None, "{item}");
        }
    }

    #[test]
    fn code_far_inside_a_list_item_or_after_a_rule_opens_no_block() {
        for above in [
            "- a\n\n          ```",
            "* * *\n\n    ```",
            "- a\n> q\n\n    ```",
        ] {
            let md = format!("{above}\n## Purpose\nSell\n");
            assert_eq!(texts(&md)[0].as_ref().unwrap().1, "Sell", "{above}");
        }
    }

    #[test]
    fn code_and_comments_are_not_read_and_an_empty_section_is_none() {
        let md = "## Purpose\n<!-- say what\nit is for -->\n\n## Users\nTBD\n```\n## Non-goals\nhidden\n```\n<!--\n## Out of scope\nhidden too\n-->\n## Goals\nA <!-- secret --> b <!-- c\nd --> e\nuse `<!--` here\n~~~\nx\n~~~\n#12 is why\n";
        assert_eq!(
            texts(md),
            [some(15, "A  b\ne\nuse `<!--` here\n#12 is why"), None, None]
        );
        assert_eq!(uncovered(md), [Part::NotFor]);
        // one that never ends hides the rest
        assert_eq!(texts("## Goals\nA\n<!-- b\nc\n## Users\nd\n")[1], None);
    }

    #[test]
    fn a_long_section_is_cut_and_says_so() {
        let md = format!("## Purpose\n{}\nmore\n", "é".repeat(MAX_SECTION));
        let [Some(s), ..] = read(&md).sections else {
            panic!()
        };
        assert!(s.cut && s.text.chars().count() == MAX_SECTION);
        // hostile input stays quick
        let slow = "a <!-- b ".repeat(20_000) + &"\na <!-- b".repeat(20_000);
        assert_eq!(uncovered(&slow).len(), 3);
    }
}
