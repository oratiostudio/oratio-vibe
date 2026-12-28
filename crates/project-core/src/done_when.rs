//! An item's acceptance check (docs/specs/companion.md, section 5): a "Done when" column, `(done when: …)` in the row, or an
//! indented line under a list row that starts with "Done when:". The first of these that says something stands.
//!
//! It is read once, when `parse` reads the row, from the line as the file has it. The item carries both the check and its text
//! without it ([`crate::Item::title`]), so nothing has to look for a check in a text later.
//!
//! Brackets inside the token are counted, so `(done when: the export (CSV) opens)` is whole, but not those in a code span. A token
//! that starts in a code span is only quoted. One that is never closed goes to the end of its line or cell, and ends with "…".

use crate::parse::{norm, plain, split_row};
use regex::Regex;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;

/// The longest acceptance check, in characters.
pub const MAX_CHECK: usize = 300;

pub(crate) const TOKEN: &[u8] = b"(done when:";

/// Whether a table column holds the acceptance check.
pub(crate) fn is_header(header: &str) -> bool {
    matches!(
        norm(header).trim(),
        "done when" | "acceptance" | "acceptance check" | "acceptance criteria"
    )
}

/// What an indented "Done when:" line says, with or without a bullet or a checkbox. A withdrawn one, `[-]`, says nothing.
pub(crate) fn line_below(line: &str) -> Option<&str> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| {
        Regex::new(r"(?i)^\s+(?:(?:[-*+]|\d+[.)])\s+)?(?:\[([ xX~/\-])\]\s+)?[*_]*done when[*_]*\s*:[*_]*\s*(.*)$")
            .unwrap()
    });
    let c = r.captures(line)?;
    match c.get(1).is_some_and(|mark| mark.as_str() == "-") {
        true => Some(""),
        false => Some(c.get(2)?.as_str()),
    }
}

/// One line without Markdown's marks, but with those in a code span: they are part of a path or a command.
fn plain_with_code(raw: &str) -> String {
    const KEPT: [(char, char); 4] = [
        ('*', '\u{1}'),
        ('_', '\u{2}'),
        ('[', '\u{3}'),
        ('`', '\u{4}'),
    ];
    let (mut out, mut at) = (String::new(), 0);
    while let Some(tick) = raw[at..].find('`').map(|i| at + i) {
        out.push_str(&raw[at..tick]);
        let run = raw[tick..].bytes().take_while(|c| *c == b'`').count();
        if let Some(end) = span_end(raw.as_bytes(), tick) {
            let kept = |c: char| KEPT.iter().find(|k| k.0 == c).map_or(c, |k| k.1);
            out.push('`');
            out.extend(raw[tick + run..end - run].chars().map(kept));
            out.push('`');
            at = end;
        } else {
            at = tick + run;
        }
    }
    out.push_str(&raw[at..]);
    let back = |c: char| KEPT.iter().find(|k| k.1 == c).map_or(c, |k| k.0);
    plain(&out).chars().map(back).collect()
}

/// A check as it is shown, or `None` when nothing is said.
pub(crate) fn said(raw: &str) -> Option<String> {
    let check = plain_with_code(raw);
    crate::goals::said(&check)?;
    if check.chars().count() <= MAX_CHECK {
        return Some(check);
    }
    let mut cut: String = check.chars().take(MAX_CHECK - 1).collect();
    cut.push('…');
    Some(cut)
}

/// The place after the code span that starts at `at`: as many backticks as it began with.
fn span_end(b: &[u8], at: usize) -> Option<usize> {
    let run = |i: usize| b[i..].iter().take_while(|c| **c == b'`').count();
    let long = run(at);
    let mut i = at + long;
    while long > 0 && i < b.len() {
        match run(i) {
            0 => i += 1,
            n if n == long => return Some(i + n),
            n => i += n,
        }
    }
    None
}

/// Where each `(done when: …)` of a raw text is, and whether it is closed.
pub(crate) fn tokens(text: &str) -> Vec<(Range<usize>, bool)> {
    let b = text.as_bytes();
    let mut out = vec![];
    // the token that is open: where it starts, and how many brackets are
    let mut open: Option<(usize, usize)> = None;
    let mut at = 0;
    while at < b.len() {
        if b[at] == b'`' {
            let run = b[at..].iter().take_while(|c| **c == b'`').count();
            at = span_end(b, at).unwrap_or(at + run);
            continue;
        }
        let next = at + 1;
        match (&mut open, b[at]) {
            (None, _) => {
                let here = b.get(at..at + TOKEN.len());
                if here.is_some_and(|s| s.eq_ignore_ascii_case(TOKEN)) {
                    open = Some((at, 1));
                    at += TOKEN.len();
                    continue;
                }
            }
            (Some((_, depth)), b'(') => *depth += 1,
            (Some((start, depth)), b')') => {
                *depth -= 1;
                if *depth == 0 {
                    out.push((*start..next, true));
                    open = None;
                }
            }
            _ => {}
        }
        at = next;
    }
    out.extend(open.map(|(start, _)| (start..b.len(), false)));
    out
}

/// Whether a raw text ends inside a check.
pub(crate) fn is_open(raw: &str) -> bool {
    tokens(raw).last().is_some_and(|(_, closed)| !closed)
}

/// How many of the cells after `at` are the rest of the one there, which was cut at a `|` that was not written `\|`: it ends in a code span
/// or a bracket, and they close it.
pub(crate) fn cut_into(cells: &[&str], at: usize) -> usize {
    let Some(cells) = cells.get(at..) else {
        return 0;
    };
    let text = cells.join("|");
    let b = text.as_bytes();
    let mut ends = cells.iter().scan(0, |end, c| {
        *end += c.len() + 1;
        Some(*end - 1)
    });
    let (mut cell, mut end) = (0, ends.next().unwrap_or(0));
    let (mut depth, mut i) = (0_usize, 0);
    loop {
        // past the ends that a code span went over
        while end < i {
            let Some(next) = ends.next() else {
                return cell;
            };
            (cell, end) = (cell + 1, next);
        }
        if i == end && depth == 0 {
            return cell;
        }
        match b.get(i) {
            None => return 0,
            Some(b'`') => match span_end(b, i) {
                Some(after) => {
                    i = after;
                    continue;
                }
                None => return 0,
            },
            Some(b'(' | b'[') => depth += 1,
            Some(b')' | b']') => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
}

/// A raw text without its checks, and the first of them that says something.
pub(crate) fn split(raw: &str) -> (String, Option<String>) {
    let (mut own, mut check) = (String::new(), None);
    let mut from = 0;
    for (at, closed) in tokens(raw) {
        own.push_str(&raw[from..at.start]);
        let inside = &raw[at.start + TOKEN.len()..at.end - usize::from(closed)];
        check = check.or_else(|| match closed {
            true => said(inside),
            false => said(inside).and_then(|_| said(&format!("{}…", inside.trim_end()))),
        });
        // "A (done when: x), depends on B" leaves no space before the comma
        own.truncate(own.trim_end().len());
        own.push_str(crate::depends::stop(&own, &raw[at.end..]));
        if raw[at.end..].starts_with(|c: char| c.is_alphanumeric() || c == '(') {
            own.push(' ');
        }
        from = at.end;
    }
    own.push_str(&raw[from..]);
    (own, check)
}

/// A raw text with as many spaces in place of each check, so that places in it stay where they are.
pub(crate) fn blank(raw: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(raw);
    for (at, _) in tokens(raw) {
        let spaces = " ".repeat(at.len());
        out.to_mut().replace_range(at, &spaces);
    }
    out
}

/// The cells of a table row as Markdown has them: a pipe written `\|` is part of a cell. Each with the number of cells that
/// `parse::split_row` makes of it.
pub(crate) fn cells(line: &str) -> Vec<(String, usize)> {
    split_row(&line.replace("\\|", "\u{1}"))
        .into_iter()
        .map(|c| (c.replace('\u{1}', "|"), 1 + c.matches('\u{1}').count()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_markdown, role_for};
    use crate::{Item, State};

    fn rows(text: &str) -> Vec<Item> {
        parse_markdown("ROADMAP.md", text, &role_for("ROADMAP.md").unwrap())
    }

    /// The title and the check of each row.
    fn read(text: &str) -> Vec<(String, Option<String>)> {
        let rows = rows(text).into_iter();
        rows.map(|i| (i.title().to_string(), i.done_when)).collect()
    }

    fn checks(text: &str) -> Vec<Option<String>> {
        read(text).into_iter().map(|r| r.1).collect()
    }

    #[test]
    fn a_text_is_split_from_its_checks() {
        for (raw, own, check) in [
            ("A (Done When: x (y)) B", "A B", Some("x (y)")),
            (
                "A (done when: `f(` is kept), depends on B",
                "A, depends on B",
                Some("f( is kept"),
            ),
            (
                "**A (done when: it `a)b` `` ` ( `` runs)** more",
                "**A** more",
                Some("it a)b ` ( runs"),
            ),
            (
                "A `(done when: quoted)` ``(done when: ` too)``",
                "A `(done when: quoted)` ``(done when: ` too)``",
                None,
            ),
            (
                "A (done when: TBD) (done when: it runs)",
                "A",
                Some("it runs"),
            ),
            ("A (done when: no :( is left", "A", Some("no :( is left…")),
            ("A (done when: )(done when", "A (done when", None),
            ("A  plain  one", "A  plain  one", None),
        ] {
            let (got, said) = split(raw);
            assert_eq!(got, own, "{raw}");
            let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(said, check.map(squash), "{raw}");
            assert_eq!(blank(raw).len(), raw.len(), "{raw}");
        }
        assert_eq!(blank("é (done when: P0) P1"), "é                 P1");
    }

    #[test]
    fn a_check_is_read_from_a_column_the_row_or_the_line_below() {
        for head in [
            "Done when",
            "Acceptance",
            "Acceptance check",
            "Acceptance criteria",
        ] {
            let md = format!("# Roadmap\n| Task | Status | {head} |\n|---|---|---|\n| One | todo | **`ls`** shows a \\| b |\n| Two | todo | - |\n| Six (done when: it is in the row) | todo | |\n");
            let said = |s: &str| Some(s.to_string());
            assert_eq!(
                read(&md),
                [
                    ("One".into(), said("ls shows a | b")),
                    ("Two".into(), None),
                    ("Six".into(), said("it is in the row"))
                ],
                "{head}"
            );
        }
        let md = "# Roadmap\n- [ ] Row A (Done When: the export (CSV) opens) (owner: Bo)\n- [ ] Row B (done when: `f(` is kept and no P0 is open)\n- [ ] Row C\n\n  Done when: it works\n  Done when: not this one\n- [ ] Row D (done when: the row)\n  - Done when: the line\n- [ ] Row E\n  - [ ] Row F\n    Done when: of F\n- [ ] Row G\n  - a note\n    Done when: of the note\n  - Done when: of G\n- [ ] Row H\nDone when: not indented\n- [ ] Row I `(done when: quoted)`\n- [ ] Row K (done when: TBD)\n  ```\n  Done when: in code\n  ```\n";
        let want = [
            ("Row A (owner: Bo)", Some("the export (CSV) opens")),
            ("Row B", Some("f( is kept and no P0 is open")),
            ("Row C", Some("it works")),
            ("Row D", Some("the row")),
            ("Row E", None),
            ("Row F", Some("of F")),
            ("Row G", Some("of G")),
            ("Row H", None),
            ("Row I (done when: quoted)", None),
            ("Row K", None),
        ];
        assert_eq!(
            read(md),
            want.map(|(t, c)| (t.to_string(), c.map(String::from)))
        );
        let long = "é".repeat(400);
        let md = format!(
            "# Roadmap\n- [ ] {} (done when: {long})\n",
            "word ".repeat(60)
        );
        assert_eq!(
            checks(&md),
            [Some(format!("{}…", "é".repeat(MAX_CHECK - 1)))]
        );
    }

    #[test]
    fn a_line_below_is_the_check_of_the_row_it_is_nested_in_or_a_row_itself() {
        // nested in nothing, though it is indented: a row like the one before it
        assert_eq!(
            read("# Roadmap\n  - [ ] One\n  - [ ] Done when: it runs\n"),
            [("One".into(), None), ("Done when: it runs".into(), None)]
        );
        assert_eq!(
            read("# Roadmap\n- [ ] One\n  - [ ] Two\n  - [ ] Done when: it runs\n"),
            [("One".into(), Some("it runs".into())), ("Two".into(), None)]
        );
        // a note is no item, so nothing would have the check
        assert_eq!(
            read("# Roadmap\n- a note\n  - [ ] Done when: it runs\n- [-] Withdrawn\n  - [ ] Done when: gone\n"),
            [("Done when: it runs".into(), None)]
        );
    }

    #[test]
    fn a_check_keeps_the_marks_in_a_code_span() {
        for (raw, want) in [
            (
                "**All** of `src/__tests__` and `src/**/*.ts`",
                "All of src/__tests__ and src/**/*.ts",
            ),
            (
                "`a[0](1)` as [the `x` page](https://e.org) says",
                "a[0](1) as the x page says",
            ),
            ("a ` alone and __b__", "a alone and b"),
        ] {
            assert_eq!(said(raw).as_deref(), Some(want), "{raw}");
        }
    }

    #[test]
    fn what_a_row_waits_for_ends_where_its_check_was() {
        let dry = "(done when: it is dry)";
        for (row, waits) in [
            (format!("- [ ] Paint, depends on Shed {dry} then gloss"), "Shed"),
            (format!("- [ ] Paint, depends on Shed {dry} and Lamp"), "Shed Lamp"),
            (format!("- [ ] Paint, depends on Shed {dry}, after Lamp"), "Shed Lamp"),
            (format!("- [ ] Paint, depends on Shed {dry}"), "Shed"),
            (format!("\n| Task | Cost | Status |\n|---|---|---|\n| Paint, depends on Shed {dry} | $90 | todo |"), "Shed"),
        ] {
            let all = rows(&format!("# Roadmap\n- [ ] Shed\n- [ ] Lamp\n{row}\n"));
            let named = crate::depends::own_and_named(all[2].title()).1;
            assert_eq!(named, waits, "{}", all[2].title());
        }
        assert_eq!(split("Write (done when: x) the docs").0, "Write the docs");
    }

    #[test]
    fn a_withdrawn_check_is_none() {
        let md = "# Roadmap\n- [ ] Ship\n  - [-] Done when: the old one opens\n  - [ ] Done when: the new one opens\n- [ ] Shed\n  - [-] Done when: gone\n";
        assert_eq!(checks(md), [Some("the new one opens".into()), None]);
    }

    #[test]
    fn a_check_belongs_to_a_row_whose_text_goes_on_in_the_next_lines() {
        for check in ["Done when: both open", "- [ ] Done when: both open"] {
            let md =
                format!("# Roadmap\n- [ ] Export as CSV and\nPDF for\nevery client\n  {check}\n");
            let want = [("Export as CSV and".into(), Some("both open".into()))];
            assert_eq!(read(&md), want, "{check}");
        }
        // after an empty line it is a paragraph of its own, and a heading ends the row
        for between in ["\nMore words.\n", "## Later\n"] {
            let md = format!("# Roadmap\n- [ ] Ship\n{between}  Done when: it runs\n");
            assert_eq!(checks(&md), [None], "{between}");
        }
    }

    #[test]
    fn a_tab_is_as_wide_as_in_markdown() {
        let md = "# Roadmap\n- [ ] Parent\n  - [ ] Child\n\tDone when: the child works\n";
        assert_eq!(checks(md), [None, Some("the child works".into())]);
        let md = "# Roadmap\n- [ ] Parent\n\t- [ ] Child\n  Done when: the parent works\n";
        assert_eq!(checks(md), [Some("the parent works".into()), None]);
    }

    #[test]
    fn a_check_column_before_the_task_does_not_take_its_place() {
        let md = "# Roadmap\n| ID | Done when | Task | Cost | Status |\n|---|---|---|---|---|\n| A1 | LLAMA | Export the report (done when: LLAMA) | $90 | todo |\n| A2 | LLAMA | | $90 | todo |\n| A3 | - | Lamp | $90 | todo |\n\n| Done when | Acceptance | Feature | Status |\n|---|---|---|---|\n| LLAMA | LLAMA | Hedge | todo |\n";
        let got = rows(md);
        let titles: Vec<&str> = got.iter().map(|i| i.title()).collect();
        assert_eq!(
            titles,
            ["A1 — Export the report", "A2", "A3 — Lamp", "Hedge"]
        );
        assert_eq!(got[0].text, "A1 — LLAMA", "the hash stays what it was");
    }

    #[test]
    fn a_column_of_an_unknown_name_says_what_an_id_does_not() {
        let md = "# Roadmap\n| ID | Acceptance criteria | Status | User story |\n|---|---|---|---|\n| US-1 | LLAMA | todo | Export as CSV |\n| 2 | LLAMA | todo | Print |\n\n| Done when | Acceptance | Deliverable | Status |\n|---|---|---|---|\n| LLAMA | LLAMA | A manual | todo |\n\n| Deliverable | Done when | Cost | Status |\n|---|---|---|---|\n| Shed | LLAMA | $90 | todo |\n";
        let got = rows(md);
        let titles: Vec<&str> = got.iter().map(|i| i.title()).collect();
        assert_eq!(
            titles,
            ["US-1 — Export as CSV", "2 — Print", "A manual", "Shed"]
        );
        let md = "# Roadmap\n| Ticket | Acceptance criteria | Priority | Depends on | Summary | Status |\n|---|---|---|---|---|---|\n| AB-1.2 | LLAMA | P1 | A1 | Export as CSV | todo |\n| [B2] (P1) | LLAMA | P1 | waiting for legal | Print | todo |\n";
        let got = rows(md);
        let titles: Vec<&str> = got.iter().map(|i| i.title()).collect();
        assert_eq!(titles, ["AB-1.2 — Export as CSV", "[B2] (P1) — Print"]);
        assert!(got.iter().all(|i| i.state == crate::State::Todo));
        for id in [
            "1 (P1)",
            "#3 P2",
            "1a",
            "2b",
            "t1",
            "M1-T2",
            "us-1.2",
            "(1)",
            "1/3",
            "1/3 (P1)",
            "P1",
            "PLATFORM-12",
        ] {
            assert!(crate::parse::is_only_an_id(id), "{id}");
        }
        for word in [
            "2FA", "i18n", "OAuth2", "K8s", "IPv6", "Print 2", "A1 Print", "Print P1",
        ] {
            assert!(!crate::parse::is_only_an_id(word), "{word}");
        }
        // a word with a digit in it is no id
        let md = "# Roadmap\n| ID | Acceptance criteria | Notes | Summary | Status |\n|---|---|---|---|---|\n| 1) | LLAMA | soon | 2FA | todo |\n| – | LLAMA | soon | Print | todo |\n\n| Feature | Acceptance criteria | Evidence | Status |\n|---|---|---|---|\n| i18n | LLAMA | docs/lang.md | todo |\n\n| # | Done when | Milestone | Status |\n|---|---|---|---|\n| 1 | LLAMA | Foundation | todo |\n";
        let got = rows(md);
        let titles: Vec<&str> = got.iter().map(|i| i.title()).collect();
        assert_eq!(titles, ["1) — 2FA", "– — Print", "i18n", "1"]);
    }

    #[test]
    fn a_check_that_was_cut_goes_on_up_to_where_it_closes() {
        for (cells, more) in [
            (&["a", "b"][..], 0),
            (&["a (b", "c)", "d"], 1),
            (&["`a", "", "b` c", "d"], 2),
            (&["[a `(`", "b]"], 1),
            (&["a (", "b", "c"], 0),
            (&["`a", "b"], 0),
            (&["a) (b", "(c)", "d) e", "f"], 2),
            (&["(a", "b) `c", "d` e", "f"], 2),
            (&["", "a"], 0),
            (&[], 0),
        ] {
            assert_eq!(cut_into(cells, 0), more, "{cells:?}");
        }
        assert_eq!(cut_into(&["a (", "b (", "c)"], 1), 1);
        // a row of very many cells is read once
        let row = format!("| 1 | ( {}| todo |", "| x ".repeat(100_000));
        let head = format!("| # | Done when {}| Status |", "| c ".repeat(100_000));
        let line = "|---".repeat(100_003);
        assert_eq!(
            rows(&format!("# Roadmap\n{head}\n{line}|\n{row}\n")).len(),
            1
        );
    }

    #[test]
    fn only_a_column_of_a_known_name_says_what_a_row_is() {
        const NO_TITLE: &str = "(a row with only an acceptance check)";
        let one = |head: &str, row: &str| {
            let line = "|---".repeat(head.matches('|').count() - 1);
            rows(&format!("# Roadmap\n{head}\n{line}|\n{row}\n")).remove(0)
        };
        for (head, row, title) in [
            (
                "| Ticket | Acceptance criteria | Component | Description | Status |",
                "| AB-1 | LLAMA | Backend | Export as CSV | todo |",
                "AB-1 — Export as CSV",
            ),
            (
                "| # | Done when | Sprint | Summary | Status |",
                "| 1 | LLAMA | Sprint 3 | Print the report | todo |",
                "1 — Print the report",
            ),
            (
                "| Done when | Acceptance | Ticket | Summary | Status |",
                "| LLAMA | LLAMA | AB-1 | Print | todo |",
                "Print",
            ),
            (
                "| ID | Done when | Definition of done | Status |",
                "| A1 | LLAMA | tests pass | todo |",
                "A1",
            ),
            (
                "| 1/3 | Done when | Task | Status |",
                "| 1/3 (P1) | LLAMA | Print | todo |",
                "1/3 (P1) — Print",
            ),
            // a check that was cut at its own `|`, in a row that lacks a cell
            (
                "| ID | Done when | Story | Status |",
                "| A1 | `ls | LLAMA` shows it | todo |",
                "A1",
            ),
            (
                "| ID | Done when | Story | Status |",
                "| A1 | it opens (a | LLAMA) | todo |",
                "A1",
            ),
            (
                "| ID | Done when | Story | Status |",
                "| A1 | `ls (` and (b) open | Print | todo |",
                "A1 — Print",
            ),
            (
                "| Done when | Task | Owner | Status |",
                "| `ls | LLAMA` shows it | Bo | todo |",
                NO_TITLE,
            ),
            (
                "| Done when | Task | Owner | Status |",
                "| `a || LLAMA` shows it | Print | todo |",
                NO_TITLE,
            ),
            (
                "| ID | Done when | Task description | Status |",
                "| A1 | LLAMA | Print | todo |",
                "A1 — Print",
            ),
            (
                "| ID | Done when | User name | Status |",
                "| A1 | LLAMA | Bo | todo |",
                "A1",
            ),
            // the task stands before the check that was cut
            (
                "| # | Done when | Task | Acceptance | Owner | Status |",
                "| 1 | LLAMA | Print | (a | LLAMA) | todo |",
                "1 — Print",
            ),
            (
                "| # | Done when | Ticket | Acceptance | Owner | Summary | Status |",
                "| 1 | LLAMA | AB-1 | (a | LLAMA) | Print | todo |",
                "1 — AB-1",
            ),
            // a bracket that nothing closes cuts nothing
            (
                "| ID | Done when | Task | Status |",
                "| A1 | no more :( on the page | Print | todo |",
                "A1 — Print",
            ),
            (
                "| # | Done when | Requirement | Status |",
                "| 1 | LLAMA | Login page | todo |",
                "1 — Login page",
            ),
        ] {
            assert_eq!(one(head, row).title(), title, "{head}");
        }
        // a remark neither blocks a row nor links it to a pull request
        for note in ["was blocked by the vendor", "similar to #42"] {
            let it = one(
                "| # | Done when | Notes | Status |",
                &format!("| 1 | LLAMA | {note} | todo |"),
            );
            assert_eq!(
                (it.title(), it.state, it.refs.len()),
                ("1", crate::State::Todo, 0)
            );
        }
    }

    #[test]
    fn a_row_of_a_table_has_its_first_two_cells_without_the_check() {
        let long = "LLAMA ".repeat(60);
        let md = format!("# Roadmap\n| Task | Done when | Cost | Status |\n|---|---|---|---|\n| Shed | LLAMA stands \\| dry | $90 | todo |\n| Door (done when: LLAMA token) | LLAMA shuts | $90 | todo |\n| Roof | LLAMA a | pipe | $90 | todo |\n| Wall | {long} | $90 | todo |\n| Gate | - | $90 | todo |\n| Path (done when: a | LLAMA) | | $90 | todo |\n\n| ID | Task | Done when | Status |\n|---|---|---|---|\n| A1 | Lamp (done when: LLAMA \\| lit) | | todo |\n\n| Done when | Task | Status |\n|---|---|---|\n| LLAMA first | | todo |\n| LLAMA P0 | Hedge | todo |\n");
        let got = rows(&md);
        let titles: Vec<&str> = got.iter().map(|i| i.title()).collect();
        let none = "(a row with only an acceptance check)";
        let want = [
            "Shed",
            "Door",
            "Roof",
            "Wall",
            "Gate — $90",
            "Path",
            "A1 — Lamp",
            none,
            "Hedge",
        ];
        assert_eq!(titles, want);
        let checks: Vec<_> = got.iter().map(|i| i.done_when.as_deref()).collect();
        assert_eq!(
            checks[..3],
            [Some("LLAMA stands | dry"), Some("LLAMA shuts"), None]
        );
        assert_eq!(checks[6], Some("LLAMA | lit"));
        // the text and the hash are what they always were
        assert_eq!(got[1].text, "Door (done when: LLAMA token) — LLAMA shuts");
        assert_eq!(got[1].hash, crate::queue::item_hash(&got[1].text));
        assert!(got.iter().all(|i| i.full_text.is_none()), "no title is cut");
    }

    #[test]
    fn a_row_without_a_check_is_stored_as_before() {
        let it = &rows("# Roadmap\n- [ ] A `x` | Add a \\| b\n")[0];
        let said = serde_json::to_string(it).unwrap();
        assert!(
            !said.contains("bare") && !said.contains("doneWhen"),
            "{said}"
        );
        let md = "# Roadmap\n| Task | Status |\n|---|---|\n| Add a \\| b | todo |\n";
        assert_eq!(rows(md)[0].bare, None);
    }

    #[test]
    fn the_words_of_a_check_say_nothing_about_the_row() {
        use State::*;
        let md = "## Next\n- Write it (done when: a blocked row says why PR #7, P0)\n- Done (done when: it is not yet wired): the parser\n- C is blocked (done when: it runs)\n- [ ] Ship (done when: `f(` waits, see Q9 #8 P1)\n";
        let got = rows(md);
        let states: Vec<State> = got.iter().map(|i| i.state).collect();
        assert_eq!(states, [Todo, Done, Blocked, Todo]);
        for i in &got {
            assert!(i.refs.is_empty(), "{:?}", i.refs);
            assert_eq!(crate::org::priority_of(i.title()), None);
        }
    }
}
