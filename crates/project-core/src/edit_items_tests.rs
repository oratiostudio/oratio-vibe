use super::*;
use std::fs;
use tempfile::TempDir;

const NOW: i64 = 1_798_200_000; // 2026-12-25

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

fn state(i: &Item, to: State) -> Edit {
    Edit::State {
        file: i.file.clone(),
        line: i.line,
        hash: i.hash.clone(),
        to,
    }
}

fn prio(i: &Item, to: Option<&str>) -> Edit {
    Edit::Priority {
        file: i.file.clone(),
        line: i.line,
        hash: i.hash.clone(),
        to: to.map(String::from),
    }
}

/// The one line that changes.
fn becomes(t: &TempDir, e: &Edit) -> String {
    let c = preview(t.path(), e, NOW).unwrap();
    assert_eq!((c.removed.len(), c.added.len()), (1, 1), "{c:?}");
    c.added[0].clone()
}

const LIST: &str = "# Roadmap\r\n\r\n## Now\r\n\r\n- [ ] A1 Build the shop (PR #3)\r\n* [~] **Bake** bread\r\n- [ ] Fix this, blocked by the oven\r\n- [x] Old thing\r\n";

#[test]
fn a_checkbox_changes_one_character() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let a = item(&t, "Build the shop");
    let c = preview(t.path(), &state(&a, State::Done), NOW).unwrap();
    assert_eq!((c.file.as_str(), c.line), ("ROADMAP.md", 5));
    assert_eq!(c.removed, ["- [ ] A1 Build the shop (PR #3)"]);
    assert_eq!(c.added, ["- [x] A1 Build the shop (PR #3)"]);
    assert_eq!((c.above.len(), c.below.len()), (2, 2));
    // every other byte, the line ends included
    let want = LIST.replace("- [ ] A1", "- [x] A1");
    assert_eq!(c.new, want.as_bytes());
    assert_eq!(
        becomes(&t, &state(&item(&t, "bread"), State::Todo)),
        "* [ ] **Bake** bread"
    );
    assert_eq!(
        fs::read_to_string(t.path().join("ROADMAP.md")).unwrap(),
        LIST
    );
}

#[test]
fn a_state_the_row_would_not_have_is_refused() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let b = item(&t, "oven");
    let e = preview(t.path(), &state(&b, State::Partial), NOW).unwrap_err();
    assert!(e.contains("still be read as blocked"), "{e}");
    assert!(preview(t.path(), &state(&b, State::Done), NOW).is_ok());
    let r = row(t.path(), &b.file, b.line, &b.hash).unwrap();
    assert_eq!((r.state, r.states), (State::Blocked, vec![State::Done]));
    let done = item(&t, "Old thing");
    assert!(preview(t.path(), &state(&done, State::Done), NOW).is_err());
    assert!(preview(t.path(), &state(&done, State::Blocked), NOW).is_err());
}

#[test]
fn a_row_that_moved_or_changed_is_refused() {
    let t = with(&[("ROADMAP.md", LIST)]);
    let a = item(&t, "Build the shop");
    fs::write(t.path().join("ROADMAP.md"), format!("- [ ] New\n{LIST}")).unwrap();
    assert!(preview(t.path(), &state(&a, State::Done), NOW)
        .unwrap_err()
        .contains("changed since"));
    fs::write(t.path().join("ROADMAP.md"), LIST.replace("shop", "stall")).unwrap();
    assert!(preview(t.path(), &state(&a, State::Done), NOW).is_err());
}

#[test]
fn a_table_row_gets_the_word_its_table_uses() {
    let t = with(&[(
        "BACKLOG.md",
        "| ID | Task | Status | Note |\n|---|---|---|---|\n| B1 | One | Shipped | a |\n| B2 | Two |  Not started  | b |\n| B3 | Three | In progress (PR #9) | c |\n",
    )]);
    let two = item(&t, "Two");
    assert_eq!(
        becomes(&t, &state(&two, State::Done)),
        "| B2 | Two |  Shipped  | b |"
    );
    // "In progress (PR #9)" is about another row
    assert_eq!(
        becomes(&t, &state(&two, State::Partial)),
        "| B2 | Two |  In progress  | b |"
    );
    assert_eq!(
        becomes(&t, &state(&item(&t, "Three"), State::Todo)),
        "| B3 | Three | Not started | c |"
    );
}

#[test]
fn words_the_app_writes_in_a_table_are_read_as_that_state() {
    for (from, to) in [
        ("Done", State::Todo),
        ("Done", State::Partial),
        ("Todo", State::Done),
    ] {
        let t = with(&[(
            "PLAN.md",
            &format!("| Task | Status |\n|---|---|\n| Alpha | {from} |\n"),
        )]);
        assert!(
            preview(t.path(), &state(&item(&t, "Alpha"), to), NOW).is_ok(),
            "{to:?}"
        );
    }
}

#[test]
fn a_bullet_and_a_spec_line_are_left_alone() {
    let t = with(&[
        ("BACKLOG.md", "- Just a bullet\n"),
        ("docs/specs/x.md", "# X\n\nStatus: in progress\n"),
    ]);
    for has in ["Just a bullet", "in progress"] {
        let i = item(&t, has);
        assert!(preview(t.path(), &state(&i, State::Done), NOW).is_err());
        let r = row(t.path(), &i.file, i.line, &i.hash).unwrap();
        assert!(
            r.states.is_empty() && r.priorities.is_empty(),
            "{has}: {r:?}"
        );
    }
}

#[test]
fn a_priority_is_added_changed_and_taken_away() {
    let t = with(&[(
        "ROADMAP.md",
        "- [ ] A1 Plain\n- [ ] P2 Front\n- [ ] End (P1)\n- [ ] **P0**: Bold\n- [ ] In P1 the middle\n- [ ] Goes on\n  here\n- [ ] A2 Goes on\n  too\n- [ ] Tail P3.\n",
    )]);
    let is = |has: &str, to: Option<&str>| becomes(&t, &prio(&item(&t, has), to));
    assert_eq!(is("Plain", Some("P1")), "- [ ] A1 Plain (P1)");
    assert_eq!(is("Front", Some("P0")), "- [ ] P0 Front");
    assert_eq!(is("Front", None), "- [ ] Front");
    assert_eq!(is("End", None), "- [ ] End");
    assert_eq!(is("Bold", None), "- [ ] Bold");
    // a word of the sentence, which the app must not take out
    for to in [None, Some("P2")] {
        assert!(preview(t.path(), &prio(&item(&t, "middle"), to), NOW)
            .unwrap_err()
            .contains("part of the text"));
    }
    assert_eq!(is("Tail", None), "- [ ] Tail.");
    // not in the middle of a sentence
    assert_eq!(
        becomes(&t, &prio(&item(&t, "Goes on"), Some("P2"))),
        "- [ ] P2 Goes on"
    );
    assert_eq!(is("A2", Some("P2")), "- [ ] A2 (P2) Goes on");
    let a = item(&t, "Plain");
    assert!(preview(t.path(), &prio(&a, Some("P7")), NOW).is_err());
    let r = row(t.path(), &a.file, a.line, &a.hash).unwrap();
    assert_eq!((r.priority, r.priorities.len()), (None, 4));
}

#[test]
fn a_priority_in_a_table_goes_where_the_table_has_it() {
    let t = with(&[
        ("BACKLOG.md", "| ID | Task | Status | Priority |\n|---|---|---|---|\n| B1 | One | Todo | |\n| B2 | Two | Todo | P3 |\n"),
        ("PLAN.md", "| ID | Task | Status |\n|---|---|---|\n| C1 | Three | Todo |\n"),
    ]);
    let is = |has: &str, to: Option<&str>| becomes(&t, &prio(&item(&t, has), to));
    assert_eq!(is("One", Some("P1")), "| B1 | One | Todo | P1 |");
    assert_eq!(is("Two", None), "| B2 | Two | Todo | — |");
    assert_eq!(is("Three", Some("P2")), "| C1 | Three (P2) | Todo |");
    let two = item(&t, "Two");
    assert_eq!(
        row(t.path(), &two.file, two.line, &two.hash)
            .unwrap()
            .priority
            .as_deref(),
        Some("P3")
    );
}

#[test]
fn what_stands_beside_a_priority_stays() {
    let t = with(&[
        ("BACKLOG.md", "| ID | Task | Priority | Status |\n|---|---|---|---|\n| B1 | One | P1 (after launch) | Todo |\n| B2 | Two | High | Todo |\n| B3 | Three | **P2** | Todo |\n| B4 | Four | P0/P1 | Todo |\n"),
        ("ROADMAP.md", "- [ ] P0/P1 split the work\n- [ ] P0-P2 sort them\n"),
    ]);
    let is = |has: &str, to: Option<&str>| {
        let c = preview(t.path(), &prio(&item(&t, has), to), NOW)?;
        Ok::<_, String>(c.added[0].clone())
    };
    assert_eq!(
        is("One", Some("P2")).unwrap(),
        "| B1 | One | P2 (after launch) | Todo |"
    );
    assert_eq!(
        is("Three", Some("P1")).unwrap(),
        "| B3 | Three | **P1** | Todo |"
    );
    assert_eq!(is("Three", None).unwrap(), "| B3 | Three | — | Todo |");
    assert!(is("One", None).is_err());
    for has in ["Two", "Four", "split", "sort"] {
        for to in [None, Some("P2"), Some("P3")] {
            assert!(is(has, to).is_err(), "{has} {to:?}");
        }
    }
}

#[test]
fn a_code_block_that_shows_a_code_block_gets_no_items() {
    let text = "- [ ] real\n\n````md\n```\n- [ ] example one\n```\n````\n";
    let t = with(&[("ROADMAP.md", text)]);
    let after: Vec<_> = places(t.path()).into_iter().map(|p| p.after).collect();
    assert_eq!(after, [1, 7]);
}

#[test]
fn a_priority_never_cuts_a_dependency() {
    let t = with(&[(
        "ROADMAP.md",
        "- [ ] A1 Build it\n- [ ] P1 Lay the table\n- [ ] Ship, depends on A1 Build it, and after P1 Lay the table\n",
    )]);
    // the row is still found by its id
    assert!(preview(t.path(), &prio(&item(&t, "A1 Build"), Some("P1")), NOW).is_ok());
    // the other row names this one with its priority, and it is the second one it names
    let table = item(&t, "P1 Lay");
    assert!(preview(t.path(), &prio(&table, Some("P2")), NOW)
        .unwrap_err()
        .contains("names this one"));
}

#[test]
fn a_new_item_can_wait_for_the_open_ones_that_have_a_name_of_their_own() {
    let t = with(&[
        ("ROADMAP.md", "- [ ] A1 Build the shed: oak, not pine\n- [x] A2 Buy wood\n- [ ] Paint\n- [ ] Paint the door\n- [ ] Move the hedge, depends on A1\n"),
        ("docs/specs/shed.md", "# Shed\n\n## Open questions\n\n- Which colour is best?\n"),
    ]);
    let names: Vec<_> = can_wait_for(t.path()).into_iter().map(|b| b.name).collect();
    assert_eq!(
        names,
        ["A1 Build the shed", "Paint the door", "Move the hedge"]
    );
    // as the window writes it, for two of them
    let new = format!(
        "Hang a lamp, depends on {}, and after {}",
        names[0], names[1]
    );
    let c = preview(t.path(), &add("ROADMAP.md", 5, &[&new]), NOW).unwrap();
    let items = parse::parse_markdown(
        "ROADMAP.md",
        std::str::from_utf8(&c.new).unwrap(),
        &parse::role_for("ROADMAP.md").unwrap(),
    );
    let waits_for = waits(&items).pop().unwrap();
    let line = |id: &String| items[id[1..].parse::<usize>().unwrap()].line;
    assert_eq!(waits_for.iter().map(line).collect::<Vec<_>>(), [1, 4]);
}

#[test]
fn a_name_brings_no_priority_and_no_goal() {
    let t = with(&[
        ("ROADMAP.md", "- [ ] P1 Lay the table\n- [ ] A3 P0: Oil the oven\n- [ ] Fix the P1 alert\n- [ ] Bake for G2\n- [ ] A4 Serve for G2\n- [ ] Buy flour (P2)\n"),
        ("GOALS.md", "# Goals\n\n- G2 Everyone eats\n"),
    ]);
    assert_eq!(crate::goals::read(t.path()).len(), 1);
    let names: Vec<_> = can_wait_for(t.path()).into_iter().map(|b| b.name).collect();
    assert_eq!(names, ["Lay the table", "Oil the oven", "A4", "Buy flour"]);
}

fn log(t: &TempDir) -> Vec<LogEntry> {
    let text = fs::read_to_string(t.path().join("DECISIONS.md")).unwrap();
    decisions::parse("DECISIONS.md", &text, LogKind::Decision)
}

fn answer(t: &TempDir, n: usize, a: &str) -> Result<Change, String> {
    let e = &log(t)[n];
    let edit = Edit::Answer {
        file: e.file.clone(),
        line: e.line,
        text: e.text.clone(),
        answer: a.into(),
    };
    preview(t.path(), &edit, NOW)
}

#[test]
fn a_decision_in_a_table_is_answered_in_its_row() {
    let t = with(&[(
        "DECISIONS.md",
        "| ID | Date | Question | Decision | By | Status |\n|---|---|---|---|---|---|\n| Q1 | | Which \\| oven? | | | Open |\n| Q2 | 2026-01-02 | Colour? | Red | Ana | Decided |\n| Q3 | | Short |\n",
    )]);
    let c = answer(&t, 0, "Gas | electric").unwrap();
    assert_eq!(
        c.added,
        ["| Q1 | 2026-12-25 | Which \\| oven? | Gas \\| electric | owner | Decided |"]
    );
    assert!(answer(&t, 1, "Blue").unwrap_err().contains("not open"));
    assert!(answer(&t, 0, "-").is_err() && answer(&t, 0, " ").is_err());
    assert!(answer(&t, 2, "Yes").is_err());
}

#[test]
fn a_decision_in_a_list_is_ticked_with_who_and_when() {
    let t = with(&[(
        "DECISIONS.md",
        "- [ ] Q1 Which oven?\n- [ ] Pick a name\n- [ ] A long one\n  goes on\n- [x] Old, decided on 2026-01-01: yes\n",
    )]);
    assert_eq!(
        answer(&t, 0, "Gas").unwrap().added,
        ["- [x] Q1 Which oven? Decided by the owner on 2026-12-25: Gas"]
    );
    assert_eq!(
        answer(&t, 1, "Bakery, for now").unwrap().added,
        ["- [x] Pick a name, decided by the owner on 2026-12-25: Bakery, for now"]
    );
    assert!(answer(&t, 2, "x y z").is_err());
}

#[test]
fn a_decision_needs_a_column_for_its_answer_and_a_decisions_file() {
    let t = with(&[
        (
            "DECISIONS.md",
            "| Decision | Status |\n|---|---|\n| Pick a name | Open |\n",
        ),
        (
            "RISKS.md",
            "| Risk | Mitigation | Status |\n|---|---|---|\n| Fire | | Open |\n",
        ),
    ]);
    assert!(answer(&t, 0, "Bakery").unwrap_err().contains("no column"));
    let edit = Edit::Answer {
        file: "RISKS.md".into(),
        line: 3,
        text: "Fire".into(),
        answer: "Water".into(),
    };
    assert!(preview(t.path(), &edit, NOW).is_err());
}

fn add(file: &str, after: u32, items: &[&str]) -> Edit {
    add_under(file, after, None, items)
}

fn add_under(file: &str, after: u32, section: Option<&str>, items: &[&str]) -> Edit {
    Edit::Add {
        file: file.into(),
        after,
        section: section.map(String::from),
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn new_items_go_after_the_last_row_of_a_section() {
    let text = "# Plan\n\n## Now\n\n* [ ] One\n  more of it\n  - detail\n\nWords.\n\n## On hold\n\n- [ ] Later\n\n## Done\n\n- [x] Old\n";
    let t = with(&[("ROADMAP.md", text)]);
    let all = places(t.path());
    let seen: Vec<_> = all
        .iter()
        .map(|p| (p.section.as_deref(), p.after, p.open))
        .collect();
    // "On hold" would make them blocked
    assert_eq!(seen, [(Some("Now"), 7, 1), (Some("Done"), 17, 0)]);
    let c = preview(
        t.path(),
        &add_under("ROADMAP.md", 7, Some("Now"), &["Two", "Three `x`"]),
        NOW,
    )
    .unwrap();
    assert!(c.removed.is_empty());
    assert_eq!(
        (c.line, c.added.as_slice()),
        (
            8,
            ["* [ ] Two".to_string(), "* [ ] Three `x`".into()].as_slice()
        )
    );
    let want = text.replace("  - detail\n", "  - detail\n* [ ] Two\n* [ ] Three `x`\n");
    assert_eq!(c.new, want.as_bytes());
    assert!(preview(
        t.path(),
        &add_under("ROADMAP.md", 13, Some("On hold"), &["Two"]),
        NOW
    )
    .is_err());
    // the line is a place, but not the one the owner saw
    assert!(preview(
        t.path(),
        &add_under("ROADMAP.md", 7, Some("Done"), &["Two"]),
        NOW
    )
    .unwrap_err()
    .contains("is gone"));
}

#[test]
fn an_escaped_pipe_stays_a_part_of_its_cell() {
    let t = with(&[
        ("BACKLOG.md", "| ID | Task | Status | Owner |\n|---|---|---|---|\n| A1 | Toggle closed \\| open | Todo | me |\n| A2 | Support x \\| y | Todo | me |\n| A3 | One | two | Todo | me |\n"),
        ("PLAN.md", "| ID | Task | Status |\n|---|---|---|\n| B1 | Support x \\| z | Todo |\n"),
    ]);
    // the reader takes "open" for the status here, so the change cannot be confirmed
    let a = item(&t, "Toggle");
    assert!(preview(t.path(), &state(&a, State::Done), NOW).is_err());
    assert_eq!(
        becomes(&t, &state(&item(&t, "A2"), State::Done)),
        "| A2 | Support x \\| y | Done | me |"
    );
    assert_eq!(
        becomes(&t, &state(&item(&t, "B1"), State::Done)),
        "| B1 | Support x \\| z | Done |"
    );
    // a stray one leaves open which cell is which
    assert!(preview(t.path(), &state(&item(&t, "A3"), State::Done), NOW).is_err());
    for has in ["Toggle", "A2", "A3", "B1"] {
        if let Ok(c) = preview(t.path(), &prio(&item(&t, has), Some("P0")), NOW) {
            assert!(!c.added[0].contains("\\ (P0)"), "{:?}", c.added);
        }
    }
}

#[test]
fn an_id_in_bold_or_code_stays_the_id() {
    for (from, to) in [
        ("**A1** Build", "**A1** (P1) Build"),
        ("`A1` Build", "`A1` (P1) Build"),
        ("**A1 Build**", "**A1 (P1) Build**"),
    ] {
        let t = with(&[("ROADMAP.md", &format!("- [ ] {from}\n  goes on\n"))]);
        let i = item(&t, "Build");
        assert_eq!(i.row_id.as_deref(), Some("A1"));
        assert_eq!(becomes(&t, &prio(&i, Some("P1"))), format!("- [ ] {to}"));
    }
}

#[test]
fn new_items_stay_out_of_comments_and_code_and_behind_details() {
    let text = "## Now\n\n- [ ] Ship it\n\n  Details of it.\n\n<!-- template:\n- [ ] Example item\n\n-->\n\n## Next\n\n```sh\n# install it\n```\n- [ ] Real item\n\nUse `<!--` here.\n";
    let t = with(&[("ROADMAP.md", text)]);
    let seen: Vec<_> = places(t.path())
        .into_iter()
        .map(|p| (p.section, p.after))
        .collect();
    assert_eq!(
        seen,
        [
            (Some("Now".into()), 5),
            (Some("Next".into()), 17),
            (None, 19)
        ]
    );
    let t = with(&[("ROADMAP.md", "- [ ] One\n\n<!-- never closed\n")]);
    assert_eq!(places(t.path()).len(), 1);
}

#[test]
fn files_named_in_the_manifest_can_change_too() {
    let t = with(&[
        (".agentic/project.toml", "schema = 1\nname = \"x\"\n\n[[trackers]]\npath = \"docs/CHOICES.md\"\nkind = \"decisions\"\n"),
        ("docs/CHOICES.md", "1. [ ] Should we sell cakes?\n"),
    ]);
    let edit = |file: &str| Edit::Answer {
        file: file.into(),
        line: 1,
        text: "Should we sell cakes?".into(),
        answer: "Yes".into(),
    };
    assert_eq!(
        becomes(&t, &edit("docs/CHOICES.md")),
        "1. [x] Should we sell cakes? Decided by the owner on 2026-12-25: Yes"
    );
    assert!(preview(t.path(), &edit("docs/OTHER.md"), NOW).is_err());
}

#[test]
fn new_items_fit_a_file_without_a_list() {
    let made = |text: &str, after: u32| {
        let t = with(&[("ROADMAP.md", text)]);
        let c = preview(t.path(), &add("ROADMAP.md", after, &["First"]), NOW).unwrap();
        String::from_utf8(c.new).unwrap()
    };
    assert_eq!(made("", 0), "- [ ] First\n");
    assert_eq!(made("# Roadmap\n", 1), "# Roadmap\n\n- [ ] First\n");
    assert_eq!(
        made("# Roadmap\r\n\r\nText", 3),
        "# Roadmap\r\n\r\nText\r\n\r\n- [ ] First\r\n"
    );
    assert_eq!(made("- [ ] a thing", 1), "- [ ] a thing\n- [ ] First\n");
    assert_eq!(
        made("| Task | Status |\n|---|---|\n| Alpha | Done |\n", 3),
        "| Task | Status |\n|---|---|\n| Alpha | Done |\n\n- [ ] First\n"
    );
    // in an open code block they would not be read
    let t = with(&[("ROADMAP.md", "```\ncode\n")]);
    assert!(places(t.path()).is_empty());
}

#[test]
fn what_cannot_be_read_back_is_not_added() {
    let t = with(&[("ROADMAP.md", "- [ ] One\n")]);
    let e = |items: &[&str]| preview(t.path(), &add("ROADMAP.md", 1, items), NOW);
    for bad in [
        vec![],
        vec![""],
        vec!["ab"],
        vec!["(in brackets)"],
        vec!["One"],
        vec!["Two", "Two"],
        vec!["\u{200b}"],
    ] {
        assert!(e(&bad).is_err(), "{bad:?}");
    }
    assert!(e(&["x"; 51]).is_err() && e(&[&"x".repeat(301)]).is_err());
    let c = e(&["Two\n## Heading <!-- hide\u{202e}\u{7}"]).unwrap();
    assert_eq!(c.added.len(), 1);
    assert!(
        c.added[0].starts_with("- [ ] Two ## Heading < !-- hide"),
        "{:?}",
        c.added
    );
    assert!(!c.added[0].contains(['\u{202e}', '\u{7}']));
}

#[test]
fn only_files_the_items_are_read_from_can_change() {
    let t = with(&[
        ("ROADMAP.md", "- [ ] One\n"),
        ("README.md", "- [ ] One\n"),
        ("RISKS.md", "- [ ] One\n"),
    ]);
    for bad in [
        "README.md",
        "../ROADMAP.md",
        "/etc/hosts",
        "",
        ".git/config",
        "RISKS.md",
    ] {
        assert!(
            preview(t.path(), &add(bad, 1, &["Two things"]), NOW).is_err(),
            "{bad}"
        );
    }
    fs::write(t.path().join("ROADMAP.md"), b"- [ ] One \xff\n").unwrap();
    assert!(preview(t.path(), &add("ROADMAP.md", 1, &["Two things"]), NOW).is_err());
}

#[test]
fn the_digest_is_that_of_the_file_and_the_change() {
    let t = with(&[("ROADMAP.md", "- [ ] One\n- [ ] Two\n")]);
    let e = state(&item(&t, "One"), State::Done);
    let a = preview(t.path(), &e, NOW).unwrap().digest;
    assert_eq!(a, preview(t.path(), &e, NOW).unwrap().digest);
    fs::write(t.path().join("ROADMAP.md"), "- [ ] One\n- [ ] Two!\n").unwrap();
    assert_ne!(a, preview(t.path(), &e, NOW).unwrap().digest);
}

fn need(id: &str, state: &str) -> Need {
    serde_json::from_value(
        json!({ "id": id, "state": state, "detail": "", "found": [], "asks": [] }),
    )
    .unwrap()
}

#[test]
fn new_items_wait_for_the_required_needs() {
    let gate = |needs: &[Need], s: &Survey, under| Gate::of(needs, Some(s), under).check();
    let none = Survey::default();
    assert!(gate(
        &[
            need("purpose", "met"),
            need("risks", "missing"),
            need("protected", "notChecked")
        ],
        &none,
        true
    )
    .is_ok());
    for open in [
        need("purpose", "missing"),
        need("data", "notChecked"),
        need("protected", "missing"),
    ] {
        let mut aside = Survey::default();
        let why = Aside {
            why: "x".into(),
            at: String::new(),
        };
        aside.aside.insert(HOLD.into(), why);
        let open = [open];
        assert!(gate(&open, &none, true)
            .unwrap_err()
            .contains("New items wait"));
        assert!(gate(&open, &aside, true).is_ok());
        assert!(
            gate(&open, &aside, false).is_err(),
            "a new project cannot set it aside"
        );
    }
}

#[test]
fn the_record_says_what_was_done_without_the_text() {
    let t = with(&[("ROADMAP.md", "- [ ] A1 Secret plan\n")]);
    let data = tempfile::tempdir().unwrap();
    let p = Project {
        path: t.path().to_string_lossy().into_owned(),
        ..Project::default()
    };
    let c = preview(t.path(), &state(&item(&t, "Secret"), State::Done), NOW).unwrap();
    note(data.path(), &p, &c, 0, NOW).unwrap();
    let c = preview(t.path(), &add("ROADMAP.md", 1, &["Another secret"]), NOW).unwrap();
    note(data.path(), &p, &c, 2, NOW).unwrap();
    let raw = fs::read_to_string(record::record_file(data.path(), &p)).unwrap();
    assert!(raw.contains("\"kind\":\"itemEdit\"") && !raw.to_lowercase().contains("secret"));
    let log = record::log_of(data.path(), &p).unwrap();
    assert!(log.damaged.is_empty() && log.unknown == 0);
    let say = |redact| {
        lines(&log, &|_| true, redact)
            .into_iter()
            .map(|l| l.1)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        say(false),
        [
            "owner set A1 in ROADMAP.md, line 1 from not started to done",
            "owner added 1 item in ROADMAP.md, line 2, while 2 required things were not met",
        ]
    );
    assert!(!say(true).join(" ").contains("ROADMAP"));
    let all = crate::audit::Range {
        time_zone: "UTC".into(),
        ..Default::default()
    };
    for (format, has) in [
        (crate::export::Format::Markdown, "Items changed in the app"),
        (crate::export::Format::Csv, "item,"),
    ] {
        let e = crate::audit::export(data.path(), &p, format, &all, true, "0", NOW).unwrap();
        let text = fs::read_to_string(e.path).unwrap();
        assert!(
            text.contains(has) && text.contains("set A1 in ROADMAP.md"),
            "{text}"
        );
    }
    assert!(!valid(
        &json!({ "by": "x", "what": "delete", "file": "", "line": 1, "row": null, "items": ["a"], "from": null, "to": null })
    ));
}

#[test]
fn a_new_item_keeps_its_check_whatever_is_in_it() {
    let t = with(&[("ROADMAP.md", "# Roadmap\n## Next\n- [ ] One\n")]);
    // as the window writes it (`checkedLines`)
    let check = "a [b] | c ] is not blocked, depends on One, [x](y) P0";
    let item = format!("Two (done when: {check})");
    let e = add_under("ROADMAP.md", 3, Some("Next"), &[&item]);
    let made = preview(t.path(), &e, NOW).unwrap().new;
    fs::write(t.path().join("ROADMAP.md"), made).unwrap();
    let rows = crate::scan::task_rows(t.path());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].state, State::Todo);
    assert_eq!(
        rows[1].done_when.as_deref(),
        Some("a [b] | c ] is not blocked, depends on One, x P0")
    );
    assert_eq!(crate::org::priority_of(rows[1].title()), None);
    // the same item is not added again with another check, or without one
    for again in [
        "Two (done when: it flies)",
        "Two",
        "One (done when: it runs)",
    ] {
        let e = add_under("ROADMAP.md", 3, Some("Next"), &[again]);
        let e = match e {
            Edit::Add {
                file,
                section,
                items,
                ..
            } => Edit::Add {
                file,
                after: 4,
                section,
                items,
            },
            e => e,
        };
        let why = preview(t.path(), &e, NOW).unwrap_err();
        assert!(why.contains("in the list already"), "{why}");
    }
}

#[test]
fn a_priority_is_never_written_into_or_read_from_a_check() {
    let table =
        "# Roadmap\n| ID | Done when | Status |\n|---|---|---|\n| A1 | no P0 is open | todo |\n";
    let list = "# Roadmap\n- [ ] P2 Ship (done when: no P0 or P1 is open)\n- [ ] Fix (done when: no P0 is open)\n";
    let t = with(&[("ROADMAP.md", table), ("BACKLOG.md", list)]);
    let set = |file: &str, line: u32, to: Option<&str>| {
        let rows = crate::scan::task_rows(t.path());
        let it = rows.iter().find(|i| i.file == file && i.line == line);
        let edit = Edit::Priority {
            file: file.into(),
            line,
            hash: it.unwrap().hash.clone(),
            to: to.map(String::from),
        };
        let new = preview(t.path(), &edit, NOW).unwrap().new;
        let new = String::from_utf8(new).unwrap();
        new.lines().nth(line as usize - 1).unwrap().to_string()
    };
    assert_eq!(
        set("ROADMAP.md", 4, Some("P1")),
        "| A1 (P1) | no P0 is open | todo |"
    );
    let checked = "Ship (done when: no P0 or P1 is open)";
    assert_eq!(
        set("BACKLOG.md", 2, Some("P3")),
        format!("- [ ] P3 {checked}")
    );
    assert_eq!(set("BACKLOG.md", 2, None), format!("- [ ] {checked}"));
    assert_eq!(
        set("BACKLOG.md", 3, Some("P1")),
        "- [ ] Fix (done when: no P0 is open) (P1)"
    );
}

#[test]
fn a_priority_goes_to_the_task_that_stands_after_a_check() {
    let head = "# Roadmap\n| ID | Done when | Task | Status |\n|---|---|---|---|\n";
    let t = with(&[(
        "ROADMAP.md",
        &format!("{head}| A1 | it opens | P1 Export | todo |\n"),
    )]);
    let a = item(&t, "A1");
    assert_eq!(
        becomes(&t, &prio(&a, Some("P2"))),
        "| A1 | it opens | P2 Export | todo |"
    );
    assert_eq!(
        becomes(&t, &prio(&a, None)),
        "| A1 | it opens | Export | todo |"
    );
    let head = "# Roadmap\n| Done when | Acceptance | Feature | Status |\n|---|---|---|---|\n";
    let t = with(&[(
        "ROADMAP.md",
        &format!("{head}| P0 is gone | it opens | Hedge | todo |\n"),
    )]);
    assert_eq!(
        becomes(&t, &prio(&item(&t, "opens"), Some("P2"))),
        "| P0 is gone | it opens | Hedge (P2) | todo |"
    );
    // a number is not the task, and neither is what the row waits for
    let head =
        "# Roadmap\n| # | Done when | Depends on | User story | Status |\n|---|---|---|---|---|\n";
    let t = with(&[(
        "ROADMAP.md",
        &format!("{head}| 2 | it prints | the export | Print | todo |\n"),
    )]);
    assert_eq!(
        becomes(&t, &prio(&item(&t, "it prints"), Some("P1"))),
        "| 2 | it prints | the export | Print (P1) | todo |"
    );
    for (head, row, after) in [
        (
            "| # | Task | Done when | Status |\n|---|---|---|---|",
            "| 1 | Print it | it prints | todo |",
            "| 1 | Print it (P1) | it prints | todo |",
        ),
        (
            "| ID | Done when | Milestone | Status |\n|---|---|---|---|",
            "| A1 | Print it | Foundation | todo |",
            "| A1 (P1) | Print it | Foundation | todo |",
        ),
    ] {
        let t = with(&[("ROADMAP.md", &format!("# Roadmap\n{head}\n{row}\n"))]);
        let it = item(&t, "Print it");
        assert_eq!(becomes(&t, &prio(&it, Some("P1"))), after);
    }
    // without a check, the first cell is what the row is
    let head = "# Roadmap\n| Feature | Owner | Status |\n|---|---|---|\n";
    let t = with(&[("ROADMAP.md", &format!("{head}| 2FA | Bo | todo |\n"))]);
    assert_eq!(
        becomes(&t, &prio(&item(&t, "2FA"), Some("P1"))),
        "| 2FA (P1) | Bo | todo |"
    );
}

#[test]
fn a_priority_is_written_beside_the_id_where_the_next_column_is_not_the_task() {
    let row = |head: &str, row: &str| {
        let line = "|---".repeat(head.matches('|').count() - 1);
        with(&[(
            "ROADMAP.md",
            &format!("# Roadmap\n{head}\n{line}|\n{row}\n"),
        )])
    };
    for id in ["1", "A1"] {
        for column in ["Owner", "Depends on", "Milestone", "Component"] {
            let t = row(
                &format!("| # | {column} | Task | Status |"),
                &format!("| {id} | Bo | Print | todo |"),
            );
            assert_eq!(
                becomes(&t, &prio(&item(&t, "Bo"), Some("P1"))),
                format!("| {id} (P1) | Bo | Print | todo |"),
                "{column}"
            );
        }
    }
    // a priority in a remark is not the row's: it is not shown, and one can be set and taken away
    let head = "| # | Done when | Notes | Status |";
    let t = row(head, "| 1 | it prints | P1, see mail | todo |");
    let it = item(&t, "it prints");
    assert_eq!(it.title(), "1");
    assert_eq!(
        becomes(&t, &prio(&it, Some("P2"))),
        "| 1 (P2) | it prints | P1, see mail | todo |"
    );
    let t = row(head, "| 1 (P2) | it prints | P1, see mail | todo |");
    assert_eq!(
        becomes(&t, &prio(&item(&t, "it prints"), None)),
        "| 1 | it prints | P1, see mail | todo |"
    );
    // beside the id also in a long row
    let long = "word ".repeat(60);
    let t = row(
        "| # | Component | Status |",
        &format!("| 1 | {long}| todo |"),
    );
    assert_eq!(
        becomes(&t, &prio(&item(&t, "word"), Some("P1"))),
        format!("| 1 (P1) | {long}| todo |")
    );
    // a cell that holds only a check is not the task
    let t = row(
        "| ID | Done when | Task | Summary | Status |",
        "| A1 | it runs | (done when: x) | Print | todo |",
    );
    let it = item(&t, "it runs");
    assert_eq!(it.title(), "A1 — Print");
    assert_eq!(
        becomes(&t, &prio(&it, Some("P1"))),
        "| A1 | it runs | (done when: x) | Print (P1) | todo |"
    );
    // a check after the task may be cut
    let t = row(
        "| ID | Task | Done when | Owner | Status |",
        "| A1 | Print | `ls | wc` shows it | todo |",
    );
    assert_eq!(
        becomes(&t, &prio(&item(&t, "Print"), Some("P1"))),
        "| A1 | Print (P1) | `ls | wc` shows it | todo |"
    );
    // the rest of a check that was cut at its own `|` is not the task
    let t = row(
        "| Done when | Task | Owner | Status |",
        "| `ls | wc` shows it | Bo | todo |",
    );
    let it = crate::scan::task_rows(t.path()).remove(0);
    assert_eq!(
        preview(t.path(), &prio(&it, Some("P1")), NOW).err(),
        Some(CELLS.to_string())
    );
    // a row keeps its name
    let t = row(
        "| # | Done when | Task | Status |",
        "| 1/3 (P1) | it prints | Print | todo |",
    );
    assert_eq!(item(&t, "it prints").title(), "1/3 (P1) — Print");
}
