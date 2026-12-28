use super::*;

fn texts(md: &str) -> Vec<Option<String>> {
    parse(md).into_iter().map(|e| e.text).collect()
}
fn some(s: &str) -> Option<String> {
    Some(s.into())
}

#[test]
fn each_part_is_the_text_below_its_heading() {
    let md = "# Discovery\n\n## Target user\nBakers in **small** towns.\n## 2. The problem:\n- Orders get [lost](x.md)\n- On paper\n## Evidence\nThree bakers said so.\n## Riskiest assumption\nThey will use a phone.\n## Cheapest way to try it\nA shared sheet for a week.\n";
    assert_eq!(
        texts(md),
        [
            some("Bakers in small towns."),
            some("- Orders get lost\n- On paper"),
            some("Three bakers said so."),
            some("They will use a phone."),
            some("A shared sheet for a week."),
        ]
    );
    let lines: Vec<_> = parse(md).iter().map(|e| e.line).collect();
    assert_eq!(lines, [Some(3), Some(5), Some(8), Some(10), Some(12)]);
}

#[test]
fn other_words_name_a_part_and_loose_ones_do_not() {
    for (h, part) in [
        ("Who it is for", Part::User),
        ("Primary audience", Part::User),
        ("Problem statement", Part::Problem),
        ("Evidence so far", Part::Evidence),
        ("Riskiest assumptions", Part::Assumption),
        ("**Smallest test**", Part::Test),
        ("How we will try it", Part::Test),
    ] {
        assert_eq!(named(h), Some(part), "{h}");
    }
    for h in [
        "Test plan",
        "API users",
        "Known problems with sync",
        "Users table",
        "Try it",
    ] {
        assert_eq!(named(h), None, "{h}");
    }
}

#[test]
fn what_is_not_written_down_is_told_apart_from_a_missing_heading() {
    let p = parse("## Problem\n<!-- say it -->\nTBD\n## Evidence\n### Interviews\n```\n## Target user\nx\n```\n");
    assert_eq!((p[0].line, &p[0].text), (None, &None));
    assert_eq!((p[1].line, &p[1].text), (Some(1), &None));
    assert_eq!((p[2].line, &p[2].text), (Some(4), &None));
}

#[test]
fn a_part_below_another_is_its_own_and_the_first_with_text_counts() {
    let md = "## Problem\nSlow.\n### Evidence\nTimed it.\n#### Detail\nTwice.\n### Today\nPaper.\n## Problem\nSecond.\n## Users\n## Target user\nBakers.\n";
    assert_eq!(
        texts(md)[..3],
        [
            some("Bakers."),
            some("Slow.\nToday:\nPaper."),
            some("Timed it.\nDetail:\nTwice."),
        ]
    );
    assert_eq!(parse(md)[0].line, Some(12));
}

#[test]
fn a_long_part_is_cut_and_says_so() {
    let md = format!("## Problem\n{}\n", "é".repeat(MAX_TEXT + 1));
    let p = &parse(&md)[1];
    assert!(p.cut && p.text.as_ref().unwrap().chars().count() == MAX_TEXT);
    let md = format!("## Problem\n{}\n", "é".repeat(MAX_TEXT));
    assert!(!parse(&md)[1].cut);
}

#[test]
fn the_template_has_every_heading_and_no_answer() {
    let p = parse(include_str!("discovery_template.md"));
    assert!(p.iter().all(|e| e.line.is_some() && e.text.is_none()));
}

#[test]
fn the_file_is_read_from_the_root_or_docs_and_its_absence_is_said() {
    let t = tempfile::tempdir().unwrap();
    let none = read(t.path());
    assert_eq!(
        (&none.file, none.unread, none.parts.len()),
        (&None, None, 5)
    );
    std::fs::create_dir(t.path().join("docs")).unwrap();
    std::fs::write(t.path().join("docs/DISCOVERY.md"), "## Problem\nDocs\n").unwrap();
    assert_eq!(read(t.path()).file.as_deref(), Some("docs/DISCOVERY.md"));
    std::fs::write(t.path().join("DISCOVERY.md"), "## Problem\nRoot\n").unwrap();
    let d = read(t.path());
    assert_eq!(d.file.as_deref(), Some("DISCOVERY.md"));
    assert_eq!(d.parts[1].text.as_deref(), Some("Root"));
}

#[test]
fn a_file_that_is_too_long_or_not_text_or_not_a_file_is_not_read() {
    let t = tempfile::tempdir().unwrap();
    let at = t.path().join("DISCOVERY.md");
    std::fs::write(&at, "x".repeat(MAX_BYTES as usize + 1)).unwrap();
    assert_eq!(read(t.path()).unread, Some(Unread::TooLong));
    std::fs::write(&at, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(read(t.path()).unread, Some(Unread::Unreadable));
    std::fs::remove_file(&at).unwrap();
    std::fs::create_dir(&at).unwrap();
    assert_eq!(read(t.path()).unread, Some(Unread::Unreadable));
}

#[cfg(unix)]
#[test]
fn no_link_is_followed_wherever_it_leads() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(t.path().join("out.md"), "## Problem\nSecret\n").unwrap();
    std::fs::write(root.join("in.md"), "## Problem\nSecret\n").unwrap();
    let at = root.join("DISCOVERY.md");
    for target in [
        t.path().join("out.md"),
        root.join("in.md"),
        t.path().join("gone"),
    ] {
        symlink(target, &at).unwrap();
        let d = read(&root);
        assert_eq!(d.unread, Some(Unread::Link));
        assert!(d.parts.iter().all(|e| e.text.is_none()));
        std::fs::remove_file(&at).unwrap();
    }
    // a linked folder
    let other = t.path().join("other");
    std::fs::create_dir(&other).unwrap();
    symlink(&other, root.join("docs")).unwrap();
    assert_eq!(read(&root).file, None);
    std::fs::write(other.join("DISCOVERY.md"), "## Problem\nSecret\n").unwrap();
    assert_eq!(read(&root).unread, Some(Unread::Link));
}

#[test]
fn a_placeholder_is_no_answer_however_it_is_written() {
    for x in ["- TBD", "TBD.", "1.", "- [ ]", "* ?", "2) tbd"] {
        let p = &parse(&format!("## Evidence\n{x}\n"))[2];
        assert_eq!((p.line, &p.text), (Some(1), &None), "{x}");
    }
    assert!(parse("## Evidence\n- [x] Asked three\n")[2].text.is_some());
}

#[test]
fn indented_and_linked_headings_count_and_nested_points_stay_nested() {
    let md = "  ## [Problem](#p)\n- Interviews\n  - none had it\n";
    assert_eq!(texts(md)[1], some("- Interviews\n  - none had it"));
    assert_eq!(texts("    ## Problem\nx\n")[1], None);
}

#[test]
fn line_breaks_count_towards_the_limit() {
    let md = format!("## Problem\n{}", "a\n".repeat(MAX_TEXT));
    let p = &parse(&md)[1];
    assert!(p.cut && p.text.as_ref().unwrap().chars().count() <= MAX_TEXT);
}

#[test]
fn names_stay_as_written_and_paragraphs_stay_apart() {
    let md = "## Problem\n\n`__init__.py` is **missing**.\n\n\nSee [this](u).\n\n## Target user\n### Teams using C#\nSmall ones.\n### Shops ###\nTwo.\n";
    assert_eq!(
        texts(md)[..2],
        [
            some("Teams using C#:\nSmall ones.\nShops:\nTwo."),
            some("`__init__.py` is missing.\n\nSee this."),
        ]
    );
}

#[test]
fn an_underlined_heading_ends_a_part_and_a_rule_does_not() {
    let md = "## Problem\nSlow.\n\nRelease notes\n-------------\nv1 shipped.\n## Evidence\n- One\n---\nTwo\n";
    assert_eq!(texts(md)[1..3], [some("Slow."), some("- One\nTwo")]);
}

#[test]
fn an_empty_table_is_no_answer() {
    let md = "## Evidence\n| Who | What |\n|---|---|\n| | |\n";
    assert_eq!(texts(md)[2], None);
    let md = "## Evidence\n| Who | What |\n|---|---|\n| Ann | Lost it |\n";
    assert_eq!(texts(md)[2], some("| Who | What |\n| Ann | Lost it |"));
}

#[test]
fn a_rule_that_underlines_nothing_cuts_no_text() {
    for above in [
        "Slow.\n```\ncode\n```",
        "Slow.\n### Interviews",
        "- Slow.\n  continued",
        ">Slow.",
    ] {
        let p = texts(&format!("## Problem\n{above}\n---\nMore.\n"));
        assert!(p[1].as_ref().unwrap().ends_with("More."), "{above}: {p:?}");
    }
}

#[test]
fn headings_and_empty_tables_show_no_marks_and_code_keeps_its_stars() {
    let md = "## Target user\n  ### Teams\nSmall.\n## Problem\nPass `**kwargs` and `**opts` to **`f`**.\n## Evidence\n###\n| Who | What |\n|-|-|\n| | |\n";
    assert_eq!(
        texts(md)[..3],
        [
            some("Teams:\nSmall."),
            some("Pass `**kwargs` and `**opts` to `f`."),
            None
        ]
    );
}

#[test]
fn a_rule_below_a_lazy_line_of_a_list_or_quote_cuts_no_text() {
    for above in [
        "- a, who all\nsaid so",
        "> a, who all\nsaid so",
        "1. a\nb\nc",
    ] {
        let p = texts(&format!("## Problem\n{above}\n---\nMore.\n"));
        assert!(p[1].as_ref().unwrap().ends_with("More."), "{above}: {p:?}");
    }
    // a paragraph of its own after a list is still a heading when underlined
    let p = texts("## Problem\n- a\n\nNotes\n---\nMore.\n");
    assert_eq!(p[1], some("- a"));
}

#[test]
fn an_emphasised_or_quoted_placeholder_is_no_answer() {
    for x in [
        "_TBD_",
        "*TBD*",
        "> TBD",
        ">",
        "- **tbd**.",
        "> > - _TBD_",
        "- > TBD",
    ] {
        assert_eq!(texts(&format!("## Evidence\n{x}\n"))[2], None, "{x}");
    }
    assert!(texts("## Evidence\n> Said by Ann\n")[2].is_some());
}

#[test]
fn a_fence_on_a_list_item_hides_no_later_part() {
    let p = texts("## Problem\n- ```\n  x\n  ```\n## Evidence\nSeen.\n");
    assert_eq!(p[2], some("Seen."));
}

#[test]
fn an_underlined_heading_below_a_list_or_quote_that_ended_still_ends_a_part() {
    for above in ["\n* * *", "- a\n---", "> q\n>", "- a\n-"] {
        let p = texts(&format!(
            "## Problem\nSlow.\n{above}\nNotes\n---\nShipped.\n"
        ));
        assert!(
            !p[1].as_ref().unwrap().contains("Shipped"),
            "{above}: {p:?}"
        );
    }
}
