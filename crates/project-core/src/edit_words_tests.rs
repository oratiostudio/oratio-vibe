use super::*;
use std::fs;
use tempfile::TempDir;

const NOW: i64 = 1_798_200_000;

fn with(files: &[(&str, &str)]) -> TempDir {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir(t.path().join(".git")).unwrap();
    for (f, text) in files {
        let at = t.path().join(f);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
    t
}

fn item(t: &TempDir, has: &str) -> Item {
    let all = crate::scan::task_rows(t.path());
    all.into_iter().find(|i| i.text.contains(has)).unwrap()
}

fn now_of(t: &TempDir, i: &Item) -> Words {
    row(t.path(), &i.file, i.line, &i.hash).unwrap().words
}

/// The change of the words the owner sees now to these.
fn edit(t: &TempDir, has: &str, part: Part, to: &str) -> Edit {
    let i = item(t, has);
    let w = now_of(t, &i);
    let was = if part == Part::Text { w.text } else { w.check };
    Edit::Words {
        file: i.file,
        line: i.line,
        hash: i.hash,
        part,
        was: was.unwrap_or_default(),
        to: to.into(),
    }
}

/// The new file, once nothing but these lines is seen to be another one.
fn new_text(t: &TempDir, e: &Edit) -> Result<String, String> {
    let c = preview(t.path(), e, NOW)?;
    let old = fs::read_to_string(t.path().join(e.file())).unwrap();
    let new = String::from_utf8(c.new.clone()).unwrap();
    let at = c.line as usize - 1;
    let end = |s: &str| s.contains("\r\n");
    assert_eq!(end(&old), end(&new));
    let (a, b): (Vec<&str>, Vec<&str>) = (
        old.split_inclusive('\n').collect(),
        new.split_inclusive('\n').collect(),
    );
    assert_eq!(a[..at], b[..at]);
    assert_eq!(a[at + c.removed.len()..], b[at + c.added.len()..]);
    Ok(new)
}

fn becomes(t: &TempDir, e: &Edit) -> String {
    let c = preview(t.path(), e, NOW).unwrap();
    assert_eq!((c.removed.len(), c.added.len()), (1, 1), "{c:?}");
    new_text(t, e).unwrap();
    c.added[0].clone()
}

fn why(t: &TempDir, e: &Edit) -> String {
    preview(t.path(), e, NOW).unwrap_err()
}

const LIST: &str = "# Roadmap\r\n\r\n- [ ] A1 Build the `shop` (PR #3)\r\n* [~] **Bake** (done when: it (all) is baked), depends on A1\r\n- [ ] Sell\r\n  - Done when: one is sold\r\n- [ ] Long and\r\n  wide\r\n- [ ] Clean, depends on Sell\r\n- [ ] Ship P1\r\n- [ ] Test (done when: `ls` runs)\r\n";

#[test]
fn the_text_of_a_checkbox_changes_and_nothing_else() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let a = item(&t, "Build");
    assert_eq!(
        now_of(&t, &a),
        Words {
            text: Some("A1 Build the `shop` (PR #3)".into()),
            check: Some(String::new())
        }
    );
    let e = edit(&t, "Build", Part::Text, "A1  Build **two** shops\n");
    assert_eq!(becomes(&t, &e), "- [ ] A1 Build **two** shops");
    // the check stays, after the words
    let e = edit(&t, "Bake", Part::Text, "Bake bread, depends on A1");
    assert_eq!(
        becomes(&t, &e),
        "* [~] Bake bread, depends on A1 (done when: it (all) is baked)"
    );
    assert_eq!(
        fs::read_to_string(t.path().join("ROADMAP.md")).unwrap(),
        LIST
    );
}

#[test]
fn a_text_that_says_something_else_of_the_item_is_refused() {
    let t = with(&[
        ("ROADMAP.md", LIST),
        ("BACKLOG.md", "- [ ] Tidy, depends on Ship\n"),
    ]);
    for (has, to, says) in [
        ("Build", "Build the shop", "id at the start"),
        ("Build", "A2 Build the shop", "id at the start"),
        ("Build", "A1 Build, blocked by rain", "read as blocked"),
        ("Build", "A1 Build (P0)", "priority"),
        ("Build", "A1 Build (done when: it stands)", "own field"),
        ("Build", " ", "empty"),
        ("Build", "TBD", "Write what"),
        ("Build", "A1 Build the `shop` (PR #3)", "there now"),
        ("Build", &"é".repeat(MAX_WORDS + 1), "longer than 2000"),
        ("Bake", "(a remark)", "read back"),
        // a backtick that takes the check with it
        ("Test", "Test `it", "read back"),
        // named by its text in this file, and in another
        ("Sell", "Buy", "Another item"),
        ("Ship P1", "Send P1", "Another item"),
        ("Clean", "Sell", "in the list already"),
    ] {
        let e = edit(&t, has, Part::Text, to);
        assert!(why(&t, &e).contains(says), "{to}: {}", why(&t, &e));
    }
    // it may wait for another one: that is what its own text says
    assert!(preview(t.path(), &edit(&t, "Clean", Part::Text, "Clean up"), NOW).is_ok());
    // what would go on in the next line
    let long = item(&t, "Long");
    assert_eq!(now_of(&t, &long), Words::default());
    let e = edit(&t, "Long", Part::Text, "Short");
    assert_eq!(why(&t, &e), MORE_LINES);
}

#[test]
fn a_comment_cannot_begin_in_new_words() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let e = edit(&t, "Build", Part::Text, "A1 Build\u{200b} <!-- it");
    assert_eq!(becomes(&t, &e), "- [ ] A1 Build < !-- it");
    let t = with(&[(
        "ROADMAP.md",
        "<!--\n- [ ] One\n-->\n- [ ] Two\n```\n- [ ] Three\n```\n",
    )]);
    let one = item(&t, "One");
    assert_eq!(now_of(&t, &one), Words::default());
    assert_eq!(why(&t, &edit(&t, "One", Part::Text, "Four")), HIDDEN);
}

#[test]
fn a_comment_that_is_there_is_never_made_visible() {
    let list = "- [ ] Fix it <!-- Bo -->\n- [ ] Sell\n  Done when: sold <!-- x -->\n";
    let goals = "- G1 Fast <!-- Bo -->\n- G2 Calm\n";
    let t = with(&[("ROADMAP.md", list), ("GOALS.md", goals)]);
    assert_eq!(now_of(&t, &item(&t, "Fix")), Words::default());
    assert_eq!(why(&t, &edit(&t, "Fix", Part::Text, "Fix all")), HIDDEN);
    assert_eq!(now_of(&t, &item(&t, "Sell")).check, None);
    assert_eq!(goal(t.path(), "GOALS.md", 1, "G1").unwrap_err(), HIDDEN);
    assert_eq!(why(&t, &goal_edit(&t, "G1", Part::Text, "Faster")), HIDDEN);
}

#[test]
fn a_mark_that_opens_or_closes_outside_the_words_is_never_cut() {
    let list =
        "- [ ] Sell\n  **Done when: one is sold**\n- [ ] Bake\n  **Done when:** it is **hot**\n";
    let goals = "- [G1 Fast](a.md)\n- [G2](b.md) Calm\n- __G3 Safe__\n- G4 Small. **Check: x**\n- G5 Big (success check: y)\n- [G6] See [it](c.md)\n- **G7 Thin. Check:** x\n";
    let t = with(&[("ROADMAP.md", list), ("GOALS.md", goals)]);
    assert_eq!(now_of(&t, &item(&t, "Sell")).check, None);
    assert_eq!(why(&t, &edit(&t, "Sell", Part::Check, "two")), MARKS);
    assert_eq!(
        becomes(&t, &edit(&t, "Bake", Part::Check, "it is done")),
        "  **Done when:** it is done"
    );
    for id in ["G1", "G2", "G3"] {
        assert_eq!(
            why(&t, &goal_edit(&t, id, Part::Text, "New")),
            MARKS,
            "{id}"
        );
    }
    for id in ["G4", "G5"] {
        assert_eq!(why(&t, &goal_edit(&t, id, Part::Check, "z")), MARKS, "{id}");
    }
    assert_eq!(why(&t, &goal_edit(&t, "G7", Part::Check, "")), MARKS);
    let e = goal_edit(&t, "G7", Part::Check, "y");
    assert_eq!(becomes(&t, &e), "- **G7 Thin. Check:** y");
    let e = goal_edit(&t, "G4", Part::Text, "Tiny");
    assert_eq!(becomes(&t, &e), "- G4 Tiny. **Check: x**");
    let e = goal_edit(&t, "G6", Part::Text, "Look");
    assert_eq!(becomes(&t, &e), "- [G6] Look");
}

#[test]
fn what_joins_letters_and_emoji_stays_where_it_was() {
    let (emoji, word) = (
        "\u{1f469}\u{200d}\u{1f4bb}",
        "\u{645}\u{6cc}\u{200c}\u{62e}",
    );
    let t = with(&[
        ("ROADMAP.md", &format!("- [ ] Ad the {emoji} page {word}\n")),
        (
            "DESIGN.md",
            &format!("# Shop\n## Non-goals\n- No {emoji}\n"),
        ),
    ]);
    let e = edit(
        &t,
        "page",
        Part::Text,
        &format!("Add the {emoji} page {word}\u{200b}\u{200d}"),
    );
    assert_eq!(
        becomes(&t, &e),
        format!("- [ ] Add the {emoji} page {word}")
    );
    let e = not_for_edit(&t, &format!("- Never {emoji}\u{200b}"));
    assert_eq!(becomes(&t, &e), format!("- Never {emoji}"));
}

#[test]
fn words_that_changed_since_the_owner_read_them_are_left() {
    // the item's hash is that of a shortened text
    let row = format!("- [ ] {}", "word ".repeat(60));
    let t = with(&[("ROADMAP.md", &format!("{row}end\n"))]);
    let text = edit(&t, "word", Part::Text, "Short");
    let check = edit(&t, "word", Part::Check, "it runs");
    fs::write(t.path().join("ROADMAP.md"), format!("{row}other\n")).unwrap();
    assert_eq!(why(&t, &text), STALE);
    // the check is not what changed
    assert!(preview(t.path(), &check, NOW).is_ok());
    let t = with(&[("ROADMAP.md", LIST)]);
    let e = edit(&t, "Sell", Part::Check, "two are sold");
    fs::write(
        t.path().join("ROADMAP.md"),
        LIST.replace("one is sold", "ten are sold"),
    )
    .unwrap();
    assert_eq!(why(&t, &e), STALE);
}

#[test]
fn the_check_of_a_list_row_changes_where_it_stands() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let is = |has: &str, to: &str| becomes(&t, &edit(&t, has, Part::Check, to));
    assert_eq!(
        now_of(&t, &item(&t, "Bake")).check.as_deref(),
        Some("it (all) is baked")
    );
    assert_eq!(
        is("Bake", "`ls` (it) shows bread"),
        "* [~] **Bake** (done when: `ls` (it) shows bread), depends on A1"
    );
    assert_eq!(is("Bake", ""), "* [~] **Bake**, depends on A1");
    assert_eq!(is("Sell", "two are sold"), "  - Done when: two are sold");
    assert_eq!(
        is("Build", "it stands"),
        "- [ ] A1 Build the `shop` (PR #3) (done when: it stands)"
    );
    for (has, to, says) in [
        ("Sell", "", "line of its own"),
        ("Build", "", "there now"),
        ("Build", "TBD", "Write what"),
        ("Build", "it :) runs", "Close every bracket"),
        ("Build", "it (`)` runs", "Close every bracket"),
        ("Build", &"é".repeat(301), "longer than 300"),
        ("Long", "it is", "more than one line"),
    ] {
        let e = edit(&t, has, Part::Check, to);
        assert!(why(&t, &e).contains(says), "{to}: {}", why(&t, &e));
    }
}

#[test]
fn a_check_is_never_taken_from_the_wrong_line() {
    let list = "- [ ] One (done when: TBD)\n- [ ] Two\n  Done when: it\n  goes on\n- [ ] Three\n  - [ ] Four\n    Done when: of four\n  - Done when: of three\n- [ ] Five (done when: never closed\n";
    let t = with(&[("ROADMAP.md", list)]);
    let is = |has: &str, to: &str| becomes(&t, &edit(&t, has, Part::Check, to));
    assert_eq!(is("One", "it runs"), "- [ ] One (done when: it runs)");
    assert_eq!(is("Three", "x (y)"), "  - Done when: x (y)");
    assert_eq!(is("Four", "it runs"), "    Done when: it runs");
    assert_eq!(is("Five", "it runs"), "- [ ] Five (done when: it runs)");
    assert_eq!(now_of(&t, &item(&t, "Two")).check, None);
    let e = edit(&t, "Two", Part::Check, "it runs");
    assert_eq!(why(&t, &e), MORE_LINES);
}

const TABLE: &str = "| ID | Task | Done when | Depends on | Status |\n|---|---|---|---|---|\n| B1 | One |  it \\| runs  | | todo |\n| B2 | Two (done when: seen) | | B1 | todo |\n| B3 | Three | — | | done |\n| B4 | Four \\| five | | | todo |\n";

#[test]
fn the_words_of_a_table_row_stay_in_their_cells() {
    let t = with(&[("BACKLOG.md", TABLE)]);
    assert_eq!(
        now_of(&t, &item(&t, "One")),
        Words {
            text: Some("One".into()),
            check: Some("it | runs".into())
        }
    );
    let is = |has: &str, part: Part, to: &str| becomes(&t, &edit(&t, has, part, to));
    assert_eq!(
        is("One", Part::Text, "One — more"),
        "| B1 | One — more |  it \\| runs  | | todo |"
    );
    assert_eq!(
        is("One", Part::Check, "it stands"),
        "| B1 | One |  it stands  | | todo |"
    );
    assert_eq!(is("One", Part::Check, ""), "| B1 | One |  —  | | todo |");
    assert_eq!(
        is("Two", Part::Text, "Two and a half"),
        "| B2 | Two and a half (done when: seen) | | B1 | todo |"
    );
    assert_eq!(
        is("Two", Part::Check, "heard"),
        "| B2 | Two (done when: heard) | | B1 | todo |"
    );
    assert_eq!(
        is("Three", Part::Check, "it runs"),
        "| B3 | Three | it runs | | done |"
    );
    assert!(why(&t, &edit(&t, "One", Part::Text, "a | b")).contains("write a |"));
    assert_eq!(now_of(&t, &item(&t, "Four")).text, None);
}

#[test]
fn a_column_that_may_not_be_the_text_is_left_alone() {
    for (head, row, text) in [
        ("| ID | Owner | Status |", "| A1 | Bo | todo |", None),
        ("| Owner | Epic | Status |", "| Bo | Print | todo |", None),
        ("| Epic | Status |", "| Print | todo |", Some("Print")),
        (
            "| Owner | Task | Status |",
            "| Bo | Print | todo |",
            Some("Print"),
        ),
        ("| ID | Task | Status |", "| A1 | Pr | int | todo |", None),
    ] {
        let line = "|---".repeat(head.matches('|').count() - 1);
        let t = with(&[("ROADMAP.md", &format!("{head}\n{line}|\n{row}\n"))]);
        let i = crate::scan::task_rows(t.path()).remove(0);
        assert_eq!(now_of(&t, &i).text.as_deref(), text, "{head} {row}");
    }
}

const GOALS: &str = "# Goals\r\n\r\n| ID | Outcome | Success check |\r\n|---|---|---|\r\n| G1 | Opens **fast** | Under 1 s |\r\n| G2 | Calm | |\r\n\r\n- **G3**: Safe. Success check: no \\| leak\r\n- G4 Small\r\n- G5 Goes on\r\n  here\r\n- **G6 Bold**. Check: x\r\n";

fn goal_edit(t: &TempDir, id: &str, part: Part, to: &str) -> Edit {
    let g = goals::read(t.path()).into_iter().find(|g| g.id == id);
    let g = g.unwrap();
    let w = goal(t.path(), &g.file, g.line, id).unwrap_or_default();
    let was = if part == Part::Text { w.text } else { w.check };
    Edit::Goal {
        file: g.file,
        line: g.line,
        id: id.into(),
        part,
        was: was.unwrap_or_default(),
        to: to.into(),
    }
}

#[test]
fn a_goal_changes_in_its_own_place() {
    let t = with(&[("GOALS.md", GOALS)]);
    let is = |id: &str, part: Part, to: &str| becomes(&t, &goal_edit(&t, id, part, to));
    use Part::{Check, Text};
    for (id, part, to, line) in [
        (
            "G1",
            Text,
            "Opens | at once",
            "| G1 | Opens \\| at once | Under 1 s |",
        ),
        ("G1", Check, "", "| G1 | Opens **fast** | — |"),
        ("G2", Check, "No alarm", "| G2 | Calm | No alarm |"),
        (
            "G3",
            Text,
            "Safer.",
            "- **G3**: Safer. Success check: no \\| leak",
        ),
        ("G3", Check, "none", "- **G3**: Safe. Success check: none"),
        ("G3", Check, "", "- **G3**: Safe"),
        ("G4", Text, "Smaller", "- G4 Smaller"),
        ("G4", Check, "1 MB", "- G4 Small. Success check: 1 MB"),
    ] {
        assert_eq!(is(id, part, to), line);
    }
    for (id, part, to, says) in [
        ("G1", Text, "", "empty"),
        ("G1", Text, "TBD", "Write what"),
        ("G1", Text, "Opens **fast**", "there now"),
        ("G4", Text, "Small. Check: 1 MB", "read back"),
        ("G5", Text, "Stops", "more than one line"),
        ("G6", Text, "Thin", "bold mark"),
    ] {
        let e = goal_edit(&t, id, part, to);
        assert!(why(&t, &e).contains(says), "{to}: {}", why(&t, &e));
    }
}

#[test]
fn a_long_goal_in_a_list_can_be_saved() {
    let t = with(&[("GOALS.md", "- G1 Fast. Success check: 1 s\n")]);
    let long = "words ".repeat(60).trim().to_string();
    let e = goal_edit(&t, "G1", Part::Text, &long);
    assert_eq!(becomes(&t, &e), format!("- G1 {long}. Success check: 1 s"));
    let e = goal_edit(&t, "G1", Part::Text, &format!("{long}. Check: 2 s"));
    assert_eq!(why(&t, &e), UNREAD);
}

#[test]
fn a_backslash_never_joins_two_cells() {
    let row = "|ID|Task|Status|\n|--|--|--|\n|B1|One|todo|\n";
    let goals = "|ID|Goal|Check|\n|--|--|--|\n|G1|Fast|1 s|\n";
    let t = with(&[("BACKLOG.md", row), ("GOALS.md", goals)]);
    for (e, line) in [
        (
            edit(&t, "One", Part::Text, "To C:\\"),
            "|B1|To C:\\ now|todo|",
        ),
        (
            goal_edit(&t, "G1", Part::Text, "To C:\\"),
            "|G1|To C:\\ now|1 s|",
        ),
    ] {
        assert_eq!(why(&t, &e), UNREAD);
        let mut e = e;
        if let Edit::Words { to, .. } | Edit::Goal { to, .. } = &mut e {
            to.push_str(" now");
        }
        assert_eq!(becomes(&t, &e), line);
    }
}

#[test]
fn a_goal_that_changed_or_is_elsewhere_is_refused() {
    let t = with(&[("GOALS.md", GOALS), ("NOTES.md", "- G4 Small\n")]);
    let e = goal_edit(&t, "G4", Part::Text, "Big");
    fs::write(t.path().join("GOALS.md"), GOALS.replace("Small", "Tiny")).unwrap();
    assert_eq!(why(&t, &e), STALE);
    let e = Edit::Goal {
        file: "NOTES.md".into(),
        line: 1,
        id: "G4".into(),
        part: Part::Text,
        was: "Small".into(),
        to: "Big".into(),
    };
    assert!(why(&t, &e).contains("goals are read from"));
    assert!(goal(t.path(), "NOTES.md", 1, "G4").is_err());
    // a table without a column for it
    let t = with(&[("GOALS.md", "| ID | Goal |\n|---|---|\n| G1 | Fast |\n")]);
    assert_eq!(goal(t.path(), "GOALS.md", 3, "G1").unwrap().check, None);
    let e = goal_edit(&t, "G1", Part::Check, "1 s");
    assert!(why(&t, &e).contains("no column"));
}

const DESIGN: &str = "# Shop\n\n## What it is for\nBread\n\n## What it will not do\n\n- No cakes  \n- No\ttea\n\n---\n\n## Users\nThe street\n";

fn not_for_edit(t: &TempDir, to: &str) -> Edit {
    let s = section(t.path()).unwrap();
    Edit::NotFor {
        file: s.file,
        was: s.text,
        to: to.into(),
    }
}

#[test]
fn what_it_will_not_do_changes_only_there() {
    for md in [DESIGN.to_string(), DESIGN.replace('\n', "\r\n")] {
        let t = with(&[("docs/DESIGN.md", &md)]);
        let s = section(t.path()).unwrap();
        assert_eq!(s.file, "docs/DESIGN.md");
        assert_eq!(s.text, "- No cakes  \n- No\ttea");
        let end = if md.contains('\r') { "\r\n" } else { "\n" };
        for (to, was, new) in [
            // lines that stay keep every byte
            (
                "- No cakes  \n- No\ttea\n- No\tjam <!-- x\n",
                "tea",
                format!("tea{end}- No    jam < !-- x"),
            ),
            ("- No\ttea", "- No cakes  ", String::new()),
            (
                "\n- No cakes  \n\nNo coffee",
                "- No\ttea",
                format!("{end}No coffee"),
            ),
        ] {
            let got = new_text(&t, &not_for_edit(&t, to)).unwrap();
            let want = match new.is_empty() {
                true => md.replace(&format!("{was}{end}"), ""),
                false => md.replace(was, &new),
            };
            assert_eq!(got, want);
        }
    }
    // at the end of a file without a line end
    let t = with(&[("DESIGN.md", "# Shop\n## Non-goals\n- No tea")]);
    let e = not_for_edit(&t, "- No tea\n- No jam");
    let new = preview(t.path(), &e, NOW).unwrap().new;
    assert!(new.ends_with(b"goals\n- No tea\n- No jam"));
}

#[test]
fn a_section_that_would_say_more_or_something_else_is_refused() {
    let t = with(&[("DESIGN.md", DESIGN)]);
    for (to, says) in [
        ("", "Write what"),
        ("TBD", "Write what"),
        ("- No cakes  \n- No\ttea", "there now"),
        ("No\n## Users\nAll", "read back"),
        ("No\n```\nx", "code block"),
        ("No\n---", "line of dashes"),
        (&"x".repeat(MAX_SECTION + 1), "longer than 4000"),
    ] {
        let e = not_for_edit(&t, to);
        assert!(why(&t, &e).contains(says), "{to}: {}", why(&t, &e));
    }
    let e = not_for_edit(&t, "No jam");
    fs::write(t.path().join("DESIGN.md"), DESIGN.replace("cakes", "pies")).unwrap();
    assert_eq!(why(&t, &e), STALE);
    for body in [
        "### Later\nNo tea",
        "No\n```\ntea\n```",
        "No <!-- tea -->",
        "",
    ] {
        let t = with(&[("DESIGN.md", &format!("# Shop\n## Non-goals\n{body}\n"))]);
        assert!(section(t.path()).is_err(), "{body}");
    }
    let both = "# Shop\n\n## Goals and non-goals\n- No tea\n";
    let t = with(&[("DESIGN.md", both)]);
    assert!(section(t.path())
        .unwrap_err()
        .contains("heading of its own"));
    // lines that came above it do not matter: the words are the same
    let t = with(&[("DESIGN.md", DESIGN)]);
    let e = not_for_edit(&t, "No jam");
    let more = DESIGN.replace("Bread", "Bread\nand rolls");
    fs::write(t.path().join("DESIGN.md"), more).unwrap();
    assert!(new_text(&t, &e).is_ok());
    // another file than the one the brief reads
    let t = with(&[("DESIGN.md", DESIGN), ("README.md", DESIGN)]);
    let Edit::NotFor { was, to, .. } = not_for_edit(&t, "No jam") else {
        unreachable!()
    };
    let file = "README.md".into();
    let e = Edit::NotFor { file, was, to };
    assert_eq!(why(&t, &e), STALE);
}

#[test]
fn a_goals_file_named_in_the_manifest_can_change_and_work_items_in_a_design_cannot() {
    let manifest = |file: &str, kind: &str| {
        format!("schema = 1\n[[trackers]]\npath = \"{file}\"\nkind = \"{kind}\"\n")
    };
    let at = ".agentic/project.toml";
    let t = with(&[
        (at, &manifest("PLAN.md", "goals")),
        ("PLAN.md", "- G1 Fast\n"),
    ]);
    let e = goal_edit(&t, "G1", Part::Text, "Faster");
    assert_eq!(becomes(&t, &e), "- G1 Faster");
    // the first row with an id has it
    let both = "# Shop\n## Non-goals\n- No tea\n## Goals\n- G1 Fast\n";
    let t = with(&[(at, &manifest("PRD.md", "goals")), ("PRD.md", both)]);
    let e = not_for_edit(&t, "- No tea\n- G1 is not about ads");
    assert!(why(&t, &e).contains("A goal"));
    let design = "# Shop\n## Non-goals\n- [ ] No tea\n";
    let t = with(&[
        (at, &manifest("DESIGN.md", "roadmap")),
        ("DESIGN.md", design),
    ]);
    let e = not_for_edit(&t, "- [ ] No jam");
    assert!(why(&t, &e).contains("work item"));
    let t = with(&[("DESIGN.md", design)]);
    let e = not_for_edit(&t, "- [ ] No jam");
    assert_eq!(becomes(&t, &e), "- [ ] No jam");
}

#[test]
fn the_record_names_what_changed_and_not_the_words() {
    let t = with(&[
        ("ROADMAP.md", LIST),
        ("GOALS.md", GOALS),
        ("DESIGN.md", DESIGN),
    ]);
    let data = tempfile::tempdir().unwrap();
    let p = Project {
        path: t.path().to_string_lossy().into_owned(),
        ..Project::default()
    };
    for e in [
        edit(&t, "Build", Part::Text, "A1 Build a secret"),
        edit(&t, "Build", Part::Check, "the secret is out"),
        goal_edit(&t, "G1", Part::Text, "Secret"),
        goal_edit(&t, "G1", Part::Check, "Secret"),
        not_for_edit(&t, "No secret"),
    ] {
        let c = preview(t.path(), &e, NOW).unwrap();
        note(data.path(), &p, &c, 0, NOW).unwrap();
    }
    let raw = fs::read_to_string(record::record_file(data.path(), &p)).unwrap();
    assert!(!raw.to_lowercase().contains("secret"));
    let log = record::log_of(data.path(), &p).unwrap();
    assert!(log.damaged.is_empty() && log.unknown == 0);
    let said = |redact| -> Vec<String> {
        let all = lines(&log, &|_| true, redact).into_iter();
        all.map(|l| l.1).collect()
    };
    assert_eq!(
        said(false),
        [
            "owner changed the text of A1 in ROADMAP.md, line 3",
            "owner changed the acceptance check of A1 in ROADMAP.md, line 3",
            "owner changed the goal G1 in GOALS.md, line 5",
            "owner changed the success check of the goal G1 in GOALS.md, line 5",
            "owner changed what the project will not do in DESIGN.md, line 8",
        ]
    );
    assert!(!said(true).join(" ").contains(".md"));
}

#[test]
fn marks_of_a_priority_are_written_with_the_text_and_leave_the_checks_as_they_are() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n- [ ] A1 Shed (done when: it is dry)\n- [ ] Door, depends on Shed\n<!-- cut line: first release -->\n- [ ] Lamp (value: low)\n\n| ID | Value | Task | Notes | Status |\n|---|---|---|---|---|\n| B1 | high | Roof | P2 | todo |\n| Cut line: first release | | | | |\n| B2 | low | Gate | wide | todo |\n",
    )]);
    let e = edit(&t, "Shed", Part::Text, "A1 Shed (goal: G1) (value: high)");
    assert!(new_text(&t, &e)
        .unwrap()
        .contains("- [ ] A1 Shed (goal: G1) (value: high) (done when: it is dry)\n"));
    // what the others refuse, they refuse with a mark too
    for (to, why) in [
        ("A2 Shed (value: high)", "The id"),
        ("A1 Shed P1 (value: high)", "priority"),
        ("A1 Shed blocked by Bo (value: high)", "blocked"),
        ("A1 Hut (value: high)", "Another item"),
    ] {
        let said = new_text(&t, &edit(&t, "A1 Shed", Part::Text, to)).unwrap_err();
        assert!(said.contains(why), "{to}: {said}");
    }
    let e = edit(&t, "Lamp", Part::Text, "Lamp");
    assert!(new_text(&t, &e).unwrap().contains("- [ ] Lamp\n"));
    // the column does not take the place of the one that names the task
    let e = edit(&t, "B1", Part::Text, "Flat roof");
    assert!(new_text(&t, &e)
        .unwrap()
        .contains("| B1 | high | Flat roof | P2 | todo |"));
    let e = edit(&t, "B2", Part::Text, "Wide gate");
    assert!(new_text(&t, &e)
        .unwrap()
        .contains("| B2 | low | Wide gate | wide | todo |"));
}

#[test]
fn a_mark_makes_no_other_item_and_a_cut_line_gives_no_word_for_a_state() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n- [ ] Shed (value: high)\n- [ ] Lamp\n\n| Task | Value | Status |\n|---|---|---|\n| Roof | high | done |\n| Cut line: first release | | |\n| Gate | low | todo |\n",
    )]);
    let said = new_text(&t, &edit(&t, "Lamp", Part::Text, "Shed")).unwrap_err();
    assert!(said.contains("in the list already"), "{said}");
    let add = Edit::Add {
        file: "ROADMAP.md".into(),
        after: 3,
        section: Some("Roadmap".into()),
        items: vec!["Shed (value: low)".into()],
    };
    let said = new_text(&t, &add).unwrap_err();
    assert!(said.contains("in the list already"), "{said}");
    let i = item(&t, "Roof");
    let state = Edit::State {
        file: i.file,
        line: i.line,
        hash: i.hash,
        to: State::Todo,
    };
    assert!(new_text(&t, &state)
        .unwrap()
        .contains("| Roof | high | todo |"));
}

#[test]
fn a_row_below_a_cut_line_in_a_table_is_edited_by_the_header_of_its_table() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n| Task | Priority | Status |\n|---|---|---|\n| Shed | P2 | done |\n<!-- cut line: first release -->\n| Gate | - | todo |\n",
    )]);
    let i = item(&t, "Gate");
    let state = Edit::State {
        file: i.file,
        line: i.line,
        hash: i.hash,
        to: State::Done,
    };
    assert!(new_text(&t, &state)
        .unwrap()
        .contains("| Gate | - | done |"));
}

#[test]
fn a_quoted_mark_tells_two_items_apart_when_one_is_added() {
    let add = |text: &str| Edit::Add {
        file: "ROADMAP.md".into(),
        after: 2,
        section: Some("Roadmap".into()),
        items: vec![text.into()],
    };
    let quoted = "Read `(value: high)`";
    let t = with(&[("ROADMAP.md", "# Roadmap\n- [ ] Read `(value: high)`\n")]);
    assert!(new_text(&t, &add(quoted))
        .unwrap_err()
        .contains("in the list already"));
    let t = with(&[("ROADMAP.md", "# Roadmap\n- [ ] Read\n")]);
    assert!(new_text(&t, &add(quoted)).is_ok());
}

#[test]
fn a_change_of_a_mark_makes_no_two_rows_the_same() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n- [ ] Write tests (goal: G1)\n- [ ] Write tests (goal: G2)\n",
    )]);
    let to = |text: &str| new_text(&t, &edit(&t, "Write tests (goal: G2)", Part::Text, text));
    assert!(to("Write tests (goal: G1)")
        .unwrap_err()
        .contains("in the list already"));
    assert!(to("Write tests (goal: G3)").is_ok());
}

#[test]
fn a_cut_line_is_no_header_and_ends_what_belongs_to_a_row() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n- [ ] One x\n  <!-- cut line: first release -->\n\n## Later\n| Cut line: first release |\n| Task | Status |\n|---|---|\n| Gate it | todo |\n| Shed it | done |\n",
    )]);
    let i = item(&t, "Gate it");
    let state = Edit::State {
        file: i.file,
        line: i.line,
        hash: i.hash,
        to: State::Done,
    };
    assert!(new_text(&t, &state).unwrap().contains("| Gate it | done |"));
    let add = Edit::Add {
        file: "ROADMAP.md".into(),
        after: 2,
        section: Some("Roadmap".into()),
        items: vec!["Two x".into()],
    };
    let text = new_text(&t, &add).unwrap();
    assert!(
        text.contains("One x\n- [ ] Two x\n  <!-- cut line"),
        "{text}"
    );
    // a note below the line stays with its row
    let note = "# Roadmap\n- [ ] One x\n  <!-- cut line: first release -->\n  - a note of One x\n";
    let t = with(&[("ROADMAP.md", note)]);
    let add = Edit::Add {
        file: "ROADMAP.md".into(),
        after: 4,
        section: Some("Roadmap".into()),
        items: vec!["Two x".into()],
    };
    let text = new_text(&t, &add).unwrap();
    assert!(
        text.ends_with("  - a note of One x\n- [ ] Two x\n"),
        "{text}"
    );
}

#[test]
fn a_priority_before_the_marks_can_be_changed() {
    let t = with(&[("ROADMAP.md", "# Roadmap\n- [ ] Shed P1 (value: high)\n")]);
    let i = item(&t, "Shed");
    let to = Edit::Priority {
        file: i.file,
        line: i.line,
        hash: i.hash,
        to: Some("P2".into()),
    };
    assert!(new_text(&t, &to)
        .unwrap()
        .contains("- [ ] Shed P2 (value: high)"));
}

#[test]
fn a_priority_behind_a_value_that_cannot_be_read_is_the_one_that_changes() {
    let t = with(&[(
        "ROADMAP.md",
        "# Roadmap\n| ID | Value | Task | Status |\n|---|---|---|---|\n| A1 | 5 | Shed P1 | todo |\n| A2 | 5 | Gate | todo |\n",
    )]);
    let rows = crate::scan::task_rows(t.path());
    let to = |of: &str, to: Option<&str>| {
        let i = rows
            .iter()
            .find(|i| i.title().contains(of))
            .unwrap()
            .clone();
        let edit = Edit::Priority {
            file: i.file,
            line: i.line,
            hash: i.hash,
            to: to.map(String::from),
        };
        new_text(&t, &edit).unwrap()
    };
    assert!(to("Shed", Some("P2")).contains("| A1 | 5 | Shed P2 | todo |"));
    assert!(to("Shed", None).contains("| A1 | 5 | Shed | todo |"));
    assert!(to("Gate", Some("P2")).contains("| A2 | 5 | Gate (P2) | todo |"));
}
