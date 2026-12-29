use super::*;
use crate::model::Item;
use crate::planning::Planned;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    dir: tempfile::TempDir,
    p: Project,
}

fn item(id: &str, state: State) -> Item {
    serde_json::from_value(serde_json::json!({
        "id": id, "text": id, "state": state, "kind": "checkbox", "file": "ROADMAP.md", "line": 1,
        "section": "", "refs": [], "tag": null,
    }))
    .unwrap()
}

/// `v1` is finished, `v2` has one open row.
fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project {
        path: dir.path().to_string_lossy().into_owned(),
        items: vec![
            item("a", State::Done),
            item("b", State::Done),
            item("c", State::Todo),
        ],
        ..Default::default()
    };
    for (id, m) in [("a", "v1"), ("b", "v2"), ("c", "v2")] {
        let said = Planned {
            milestone: Some(m.into()),
            ..Default::default()
        };
        p.planned.insert(id.into(), said);
    }
    Fix {
        data: tempfile::tempdir().unwrap(),
        dir,
        p,
    }
}

impl Fix {
    fn page(&self) -> Page {
        read(self.data.path(), &self.p).unwrap()
    }
    fn say(&self, milestone: &str, lesson: &str) -> Result<(), String> {
        add(self.data.path(), &self.p, milestone, lesson, NOW)
    }
    fn take(&self, seq: u64) {
        take_back(self.data.path(), &self.p, seq, NOW).unwrap()
    }
    fn of(&self, milestone: &str) -> Vec<Lesson> {
        self.page().milestones.remove(milestone).unwrap_or_default()
    }
    fn text(&self) -> String {
        let file = record::record_file(self.data.path(), &self.p);
        std::fs::read_to_string(file).unwrap_or_default()
    }
}

#[test]
fn only_a_finished_milestone_takes_a_lesson() {
    let f = fix();
    assert_eq!(f.page(), Page::default());
    for m in ["v2", "v3", ""] {
        assert!(f.say(m, "Test first").unwrap_err().contains("done"), "{m}");
    }
    assert_eq!(f.text(), "");
    f.say("v1", "  Test first  ").unwrap();
    let lessons = f.of("v1");
    assert_eq!(lessons.len(), 1);
    assert_eq!(lessons[0].text, "Test first");
    assert_eq!(lessons[0].rule, "- Test first");
    assert_eq!(lessons[0].there, Some(false));
    // the record holds the milestone's digest, not its words, and survives a full read
    assert!(!f.text().contains("\"v1\""));
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    assert!(log.damaged.is_empty() && log.unknown == 0);
    // nothing is written into the project
    assert_eq!(std::fs::read_dir(f.dir.path()).unwrap().count(), 0);
}

#[test]
fn a_lesson_is_one_bounded_line() {
    let f = fix();
    let long = "x".repeat(MAX_LESSON + 1);
    for bad in [
        "",
        "   ",
        "- ",
        "two\nlines",
        "a\u{2028}b",
        "a\u{202e}b",
        &long,
    ] {
        assert!(f.say("v1", bad).is_err(), "{bad:?}");
    }
    assert_eq!(f.text(), "");
    f.say("v1", &"x".repeat(MAX_LESSON)).unwrap();
    f.say("v1", "- Keep `a\\b` short").unwrap();
    // one marker, and the words as typed
    assert_eq!(f.of("v1")[1].rule, "- Keep `a\\b` short");
    let before = f.text();
    f.say("v1", "Keep `a\\b` short").unwrap();
    assert_eq!(f.text(), before, "the same lesson is not saved twice");
    for n in 2..MAX_LESSONS {
        f.say("v1", &format!("lesson {n}")).unwrap();
    }
    assert!(f.say("v1", "one more").unwrap_err().contains("at most"));
}

#[test]
fn a_pasted_list_line_gets_one_marker() {
    for typed in [
        "- Run tests",
        "* Run tests",
        "+ Run tests",
        "1. Run tests",
        "12) Run tests",
        "- [ ] Run tests",
        "1. [x] Run tests",
    ] {
        let f = fix();
        f.say("v1", typed).unwrap();
        assert_eq!(f.of("v1")[0].rule, "- Run tests", "{typed}");
    }
    for typed in [
        "-5 is a bad limit",
        "[ ] means not started",
        "1.5 seconds at most",
        "[id] stays in the path",
        "é. stays",
    ] {
        let f = fix();
        f.say("v1", typed).unwrap();
        assert_eq!(f.of("v1")[0].text, typed);
    }
    for bare in ["-", "1.", "- [ ]"] {
        assert!(fix().say("v1", bare).is_err(), "{bare}");
    }
}

#[test]
fn nothing_is_added_beside_lessons_of_an_unreadable_address() {
    let f = fix();
    let line = json!({"by": "owner", "milestone": digest("v1"), "lesson": "old", "repo": "o/r"});
    let file = record::record_file(f.data.path(), &f.p);
    record::add_line(&file, NOW, |_| Ok(Some((KIND, line)))).unwrap();
    // the folder has no `origin`
    assert!(f.page().unsure);
    assert!(f.say("v1", "old").unwrap_err().contains("GitHub address"));
}

#[test]
fn a_lesson_is_taken_back_and_its_line_stays() {
    let f = fix();
    f.say("v1", "first").unwrap();
    f.say("v1", "second").unwrap();
    let first = f.of("v1")[0].seq;
    f.take(first);
    assert_eq!(f.of("v1").len(), 1);
    assert_eq!(f.of("v1")[0].text, "second");
    assert!(f.text().contains("first"));
    let before = f.text();
    f.take(first);
    f.take(999);
    assert_eq!(f.text(), before);
    f.say("v1", "first").unwrap();
    assert_eq!(f.of("v1").len(), 2);
}

#[test]
fn a_lesson_goes_by_the_milestones_text() {
    let mut f = fix();
    f.say("v1", "kept").unwrap();
    // open again: the lesson stays, a new one waits
    f.p.items[0].state = State::Todo;
    assert_eq!(f.of("v1").len(), 1);
    assert!(f.say("v1", "new").is_err());
    f.p.planned.get_mut("a").unwrap().milestone = Some("v1 final".into());
    assert!(f.page().milestones.is_empty());
    f.p.planned.get_mut("a").unwrap().milestone = Some("v1".into());
    assert_eq!(f.of("v1").len(), 1);
}

#[test]
fn says_whether_agents_md_has_exactly_that_line() {
    let f = fix();
    f.say("v1", "Test first").unwrap();
    let agents = f.dir.path().join("AGENTS.md");
    for (text, there) in [
        ("# Rules\n\n- Test first\n", true),
        ("\u{feff}- Test first\r\n", true),
        ("  - Test first  \n", true),
        ("- Test first, then code\n", false),
        ("Test first\n", false),
        ("", false),
    ] {
        std::fs::write(&agents, text).unwrap();
        assert_eq!(f.of("v1")[0].there, Some(there), "{text:?}");
        assert_eq!(std::fs::read_to_string(&agents).unwrap(), text);
    }
    std::fs::write(&agents, "x".repeat(2_000_000)).unwrap();
    assert_eq!(f.page().unread, Some(Unread::TooLong));
    assert_eq!(f.of("v1")[0].there, None);
}

#[cfg(unix)]
#[test]
fn a_linked_agents_md_is_not_followed() {
    let f = fix();
    f.say("v1", "Test first").unwrap();
    let out = tempfile::tempdir().unwrap();
    std::fs::write(out.path().join("x.md"), "- Test first\n").unwrap();
    std::os::unix::fs::symlink(out.path().join("x.md"), f.dir.path().join("AGENTS.md")).unwrap();
    assert_eq!(f.page().unread, Some(Unread::Link));
    assert_eq!(f.of("v1")[0].there, None);
}
