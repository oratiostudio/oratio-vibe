//! What the headings of a design document cover, and the text below them. Readiness asks whether a part is there, the project brief
//! (`brief`) reads it: both go by the rules here.

use regex::Regex;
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

/// The parts that a heading, in lower case, is about.
fn covers(heading: &str) -> Vec<Part> {
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let [not, case, purpose, who] = R.get_or_init(|| {
        let no = r"(?:will not|won['’]t|does not|doesn['’]t|do not|don['’]t|is not|isn['’]t)";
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
/// that stands alone ("Overview"), `None` when it can be about something else ("Architecture overview", "Who reviews a release").
fn rank(heading: &str, part: Part) -> Option<u8> {
    static R: OnceLock<[Regex; 6]> = OnceLock::new();
    let [purpose, general, users, who, not, not_who] = R.get_or_init(|| {
        let own = r"^(?:(?:the|our|a|an|this|product|project|app|main|target|primary|intended) )*";
        let more = r"(?: ?(?:and|or|&|/|,) ?.*)?$";
        [
            &format!(r"{own}(?:purpose|vision|mission|what (?:it is|it['’]s|it does|this is)(?: for| about)?){more}"),
            &format!(r"{own}(?:overview|summary|introduction|goals?|problem(?: statement)?|why(?: this(?: (?:app|project|product|tool))?| (?:it|we|this(?: \w+)?) (?:exists?|matters?|built|build|made|make|is needed)\b.*)?|about(?: (?:it|this|the (?:app|project|product)))?){more}"),
            &format!(r"{own}(?:users?|audience|customers?|personas?){more}"),
            r"^who (?:it is|it['’]s|is it|this is|is this|it serves|uses|will use|(?:\w+ ){1,3}is for)\b.*",
            r"\bnon[- ]?goals?\b|\bscope\b|\b(?:will not|won['’]t)\b",
            r"\bnot\b|n['’]t\b",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let h = heading
        .trim_start_matches(|c: char| !c.is_alphabetic())
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    // "App: an overview"
    let h = h.rsplit_once(": ").map_or(h, |(_, last)| last.trim());
    match part {
        Part::Purpose if purpose.is_match(h) => Some(0),
        Part::Purpose => general.is_match(h).then_some(1),
        Part::Users if users.is_match(h) => Some(0),
        Part::Users => (who.is_match(h) && !not_who.is_match(h)).then_some(0),
        Part::NotFor => Some(u8::from(!not.is_match(h))),
    }
}

/// The lines of a Markdown text that a reader sees, with their numbers: without code blocks and comments.
fn shown(md: &str) -> Vec<(u32, String)> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = vec![];
    let mut fence: Option<&str> = None;
    let mut comment = false;
    for (n, line) in lines.iter().enumerate() {
        if !comment {
            let t = line.trim_start();
            let mark = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
            match (fence, mark) {
                (Some(open), Some(m)) if open == m => fence = None,
                (None, Some(m)) => fence = Some(m),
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
fn is_heading(line: &str) -> bool {
    let after = line.trim_start_matches('#').chars().next();
    line.starts_with('#') && !after.is_some_and(|c| c.is_ascii_digit())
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

/// The parts whose only headings can be about something else, so that it cannot be told whether they are written down.
pub(crate) fn unclear(md: &str) -> Vec<Part> {
    let mut found: [Option<bool>; 3] = [None; 3];
    for (_, l) in shown(md).iter().filter(|(_, l)| is_heading(l)) {
        let l = l.to_lowercase();
        for p in covers(&l) {
            let clear = &mut found[p as usize];
            *clear = Some(*clear == Some(true) || rank(&l, p).is_some());
        }
    }
    let mut out = Part::ALL.to_vec();
    out.retain(|p| found[*p as usize] == Some(false));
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
    /// Lines with something in them, as they are written, up to a limit.
    pub text: String,
    pub cut: bool,
}

/// The text below the heading that names each part best and has any, in the order of [`Part::ALL`]. A section goes on to the next heading
/// of the same or a higher level. A heading below it that names another part is left out with its text, and the section says so. A part
/// whose only headings can be about something else has no text here (see [`unclear`]).
pub(crate) fn sections(md: &str) -> [Option<Section>; 3] {
    let lines = shown(md);
    struct Head {
        at: usize,
        level: usize,
        about: Vec<(Part, u8)>,
    }
    let heads: Vec<Head> = lines
        .iter()
        .enumerate()
        .filter(|(_, (_, l))| is_heading(l))
        .map(|(at, (_, l))| {
            let l = l.to_lowercase();
            let about = covers(&l).into_iter();
            Head {
                at,
                level: l.chars().take_while(|c| *c == '#').count(),
                about: about.filter_map(|p| Some((p, rank(&l, p)?))).collect(),
            }
        })
        .collect();
    // the title of a document says "overview" of everything below it, so a heading of its own comes first
    let title = heads.first().is_some_and(|h| h.level == 1)
        && heads.iter().filter(|h| h.level == 1).count() == 1;
    let body = |n: usize, part: Part| -> Option<Section> {
        let h = &heads[n];
        let other = |x: &Head| !x.about.is_empty() && x.about.iter().all(|(p, _)| *p != part);
        // of a title, what stands before the first part of its own: the rest is the document
        let ends = |x: &&Head| x.level <= h.level || (title && n == 0 && other(x));
        let end = heads[n + 1..].iter().find(ends);
        let end = end.map_or(lines.len(), |x| x.at);
        let (mut text, mut left, mut cut) = (String::new(), MAX_SECTION, false);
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
            text,
            cut,
        })
    };
    Part::ALL.map(|part| {
        let mut order: Vec<(bool, u8, usize)> = heads
            .iter()
            .enumerate()
            .flat_map(|(n, h)| h.about.iter().map(move |(p, r)| (n, *p, *r)))
            .filter(|(_, p, _)| *p == part)
            .map(|(n, _, r)| (title && n == 0, r, n))
            .collect();
        order.sort();
        order.iter().find_map(|(_, _, n)| body(*n, part))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(md: &str) -> [Option<(u32, String)>; 3] {
        sections(md).map(|s| s.map(|s| (s.line, s.text)))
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
        assert_eq!(unclear(md), [Part::Users]);
        assert!(unclear("## Users\nTBD\n").is_empty());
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
    fn a_part_within_another_is_left_out_and_what_follows_it_is_kept() {
        let md = "## What it will not do\n### Hosting\nNo servers\n### Why\nWe are few\n#### More\nStill\n### Billing\nNo payments\n## Next\nx\n";
        let [_, _, Some(s)] = sections(md) else {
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
        let [Some(s), ..] = sections(&md) else {
            panic!()
        };
        assert!(s.cut && s.text.chars().count() == MAX_SECTION);
        // hostile input stays quick
        let slow = "a <!-- b ".repeat(20_000) + &"\na <!-- b".repeat(20_000);
        assert_eq!(uncovered(&slow).len(), 3);
    }
}
