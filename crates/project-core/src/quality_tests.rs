use super::*;
use std::collections::BTreeSet;
use std::fs;

fn with(rel: &str, text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join(rel);
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, text).unwrap();
    dir
}

fn check<'a>(q: &'a Quality, id: &str) -> &'a Check {
    q.checks.iter().find(|c| c.id == id).unwrap()
}

#[test]
fn every_kind_of_the_survey_has_checks_of_all_four_areas() {
    let kinds = survey::questions().iter().find(|q| q.id == "kind").unwrap();
    let kinds: BTreeSet<&str> = kinds.choice_ids().collect();
    assert_eq!(
        lists().keys().map(String::as_str).collect::<BTreeSet<_>>(),
        kinds
    );
    let mut ids = BTreeSet::new();
    for list in lists().values() {
        for area in [
            Area::Security,
            Area::Privacy,
            Area::Accessibility,
            Area::Speed,
        ] {
            assert!(list.iter().any(|b| b.area == area));
        }
        for b in list {
            assert!(ids.insert(&b.id), "{}", b.id);
            assert!(!b.text.contains("-->"));
        }
    }
}

#[test]
fn only_the_strict_form_counts() {
    let md = "# Quality bar\n\
- [x] WEB-SEC1: tried with curl\n\
- [ ] WEB-SEC2\n\
- [X] WEB-PRIV1:\n\
\x20\x20- [x] WEB-PRIV2\n\
* [x] WEB-A11Y1\n\
- [x] WEB-A11Y2 done\n\
- [x] PHONE-SEC1\n\
<!--\n- [x] WEB-SPEED1\n-->\n\
```\n- [x] WEB-SPEED2\n```\n";
    let dir = with("docs/QUALITY.md", md);
    let q = page(dir.path(), Some("web"));
    assert_eq!(q.file.as_deref(), Some("docs/QUALITY.md"));
    let one = check(&q, "WEB-SEC1");
    assert_eq!(
        (one.said, one.note.as_deref(), one.line),
        (Said::Done, Some("tried with curl"), Some(2))
    );
    assert_eq!(check(&q, "WEB-SEC2").said, Said::NotDone);
    assert_eq!(check(&q, "WEB-PRIV1").said, Said::Done);
    assert_eq!(check(&q, "WEB-PRIV1").note, None);
    for id in [
        "WEB-PRIV2",
        "WEB-A11Y1",
        "WEB-A11Y2",
        "WEB-SPEED1",
        "WEB-SPEED2",
    ] {
        assert_eq!(check(&q, id).said, Said::Missing, "{id}");
    }
    // indented, another list mark, no colon, another kind's id
    assert_eq!(q.others, 4);
}

#[test]
fn a_line_that_is_not_ticked_wins_and_the_template_reads_back_as_nothing_done() {
    let md = "- [x] TOOL-SEC1: yes\n- [ ] TOOL-SEC1: not after all\n- [x] TOOL-SEC1\n";
    let dir = with("QUALITY.md", md);
    let q = page(dir.path(), Some("tool"));
    let one = check(&q, "TOOL-SEC1");
    assert_eq!(
        (one.said, one.note.as_deref()),
        (Said::NotDone, Some("not after all"))
    );

    let none = tempfile::tempdir().unwrap();
    let whole = page(none.path(), Some("tool")).template;
    let dir = with("QUALITY.md", &whole);
    let q = page(dir.path(), Some("tool"));
    assert!(q
        .checks
        .iter()
        .all(|c| c.said == Said::NotDone && c.note.is_none()));
    assert_eq!(q.others, 0);
}

#[test]
fn says_an_unknown_kind_a_missing_file_and_one_it_will_not_read() {
    let dir = with("QUALITY.md", "- [x] WEB-SEC1\n");
    for kind in [None, Some("spaceship")] {
        assert_eq!(page(dir.path(), kind), Quality::default());
    }
    let none = tempfile::tempdir().unwrap();
    let q = page(none.path(), Some("web"));
    assert_eq!((q.file.as_deref(), q.unread), (None, None));
    assert!(q.checks.iter().all(|c| c.said == Said::Missing));
    let long = with("QUALITY.md", &"x".repeat(200_001));
    assert_eq!(page(long.path(), Some("web")).unread, Some(Unread::TooLong));
}

#[cfg(unix)]
#[test]
fn follows_no_link() {
    let other = with("QUALITY.md", "- [x] WEB-SEC1\n");
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(
        other.path().join("QUALITY.md"),
        dir.path().join("QUALITY.md"),
    )
    .unwrap();
    let q = page(dir.path(), Some("web"));
    assert_eq!(q.unread, Some(Unread::Link));
    assert_eq!(check(&q, "WEB-SEC1").said, Said::Missing);
}

#[test]
fn what_is_copied_into_a_file_unticks_nothing() {
    let md = "- [x] TOOL-SEC1: yes\n";
    let dir = with("QUALITY.md", md);
    let q = page(dir.path(), Some("tool"));
    assert!(!q.template.contains("TOOL-SEC1") && !q.template.contains("# Quality bar"));
    fs::write(dir.path().join("QUALITY.md"), format!("{md}{}", q.template)).unwrap();
    let q = page(dir.path(), Some("tool"));
    assert_eq!(check(&q, "TOOL-SEC1").said, Said::Done);
    assert!(q.checks.iter().all(|c| c.said != Said::Missing));
    assert_eq!(q.template, "");
}

#[test]
fn a_long_note_says_that_it_is_cut() {
    let md = format!(
        "- [x] WEB-SEC1: {}\n- [x] WEB-SEC2: short\n",
        "a".repeat(301)
    );
    let dir = with("QUALITY.md", &md);
    let q = page(dir.path(), Some("web"));
    let one = check(&q, "WEB-SEC1");
    assert_eq!((one.note.as_ref().unwrap().len(), one.cut), (300, true));
    assert!(!check(&q, "WEB-SEC2").cut);
}

#[test]
fn the_kind_is_the_survey_answer_in_the_record() {
    let (dir, data) = (with("QUALITY.md", ""), tempfile::tempdir().unwrap());
    let project = Project {
        name: "app".into(),
        path: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    survey::accept(data.path(), &project, 1).unwrap();
    let say = |choice, text| {
        survey::answer(data.path(), &project, "kind", choice, text, &[], 1).unwrap();
        read(data.path(), &project).unwrap()
    };
    assert_eq!(read(data.path(), &project).unwrap().kind, None);
    let q = say(Some("phone"), None);
    assert_eq!(q.kind.as_deref(), Some("phone"));
    assert!(q.checks.iter().all(|c| c.id.starts_with("PHONE-")));
    assert_eq!(say(None, Some("A watch face")), Quality::default());
}
