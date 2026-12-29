use super::*;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    _dir: tempfile::TempDir,
    p: Project,
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let p = Project {
        path: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    Fix {
        data: tempfile::tempdir().unwrap(),
        _dir: dir,
        p,
    }
}

impl Fix {
    fn page(&self) -> Page {
        read(self.data.path(), &self.p).unwrap()
    }
    fn on(&self, on: bool) {
        set_on(self.data.path(), &self.p, on, NOW).unwrap()
    }
    fn say(&self, id: &str, done: bool, note: &str) -> Result<(), String> {
        mark(self.data.path(), &self.p, id, done, note, NOW)
    }
    fn of(&self, id: &str) -> Line {
        self.page().lines.into_iter().find(|l| l.id == id).unwrap()
    }
    fn file(&self) -> std::path::PathBuf {
        record::record_file(self.data.path(), &self.p)
    }
    fn text(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap_or_default()
    }
}

#[test]
fn the_list_is_off_until_the_owner_turns_it_on() {
    let f = fix();
    assert_eq!(f.page(), Page::default());
    assert!(f.say("MON1", true, "").unwrap_err().contains("off"));
    f.on(false);
    assert_eq!(f.text(), "", "reading and saying no again add nothing");
    f.on(true);
    let page = f.page();
    assert!(page.on);
    let ids: Vec<&str> = page.lines.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(
        ids,
        ["MON1", "MON2", "MON3", "BAK1", "BAK2", "BAK3", "INC1", "INC2", "INC3"]
    );
    assert!(page.lines.iter().all(|l| l.done.is_none() && !l.changed));
}

#[test]
fn a_mark_holds_with_its_note_and_is_taken_back() {
    let f = fix();
    f.on(true);
    f.say("BAK1", true, "  every night  ").unwrap();
    let done = f.of("BAK1").done.unwrap();
    assert_eq!(done.note.as_deref(), Some("every night"));
    let before = f.text();
    f.say("BAK1", true, "every night").unwrap();
    assert_eq!(f.text(), before);
    f.say("BAK1", true, "").unwrap();
    assert_eq!(f.of("BAK1").done.unwrap().note, None);
    // off keeps the marks, on shows them again
    f.on(false);
    assert!(f.page().lines.is_empty());
    f.on(true);
    assert!(f.of("BAK1").done.is_some());
    f.say("BAK1", false, "a note that is not kept").unwrap();
    assert_eq!(f.of("BAK1").done, None);
    let before = f.text();
    f.say("BAK1", false, "").unwrap();
    f.say("INC1", false, "").unwrap();
    assert_eq!(f.text(), before, "nothing to take back");
    assert!(!before.contains("a note that is not kept"));
    assert!(
        !before.contains("copied on a schedule"),
        "no words of a line"
    );
    let log = record::events_of(f.data.path(), &f.p, KIND).unwrap();
    assert!(log.iter().all(|e| valid(&e.data)));
}

#[test]
fn a_mark_is_for_the_words_of_its_line() {
    let f = fix();
    f.on(true);
    f.say("MON2", true, "").unwrap();
    let digest = digest_of(&f.of("MON2").text).unwrap();
    std::fs::write(f.file(), f.text().replace(&digest, &"a".repeat(64))).unwrap();
    let line = f.of("MON2");
    assert_eq!((line.done, line.changed), (None, true));
    f.say("MON2", true, "").unwrap();
    assert!(!f.of("MON2").changed);
}

#[test]
fn a_mark_for_another_repository_is_left_out() {
    let f = fix();
    f.on(true);
    f.say("INC2", true, "").unwrap();
    let text = f.text().replace("\"repo\":null", "\"repo\":\"other/repo\"");
    std::fs::write(f.file(), text).unwrap();
    let page = f.page();
    assert!(page.on && page.unsure);
    assert_eq!(f.of("INC2").done, None);
}

fn set_origin(f: &Fix, repo: &str) {
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(&f.p.path)
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    let _ = std::process::Command::new("git")
        .args(["remote", "remove", "origin"])
        .current_dir(&f.p.path)
        .output();
    let url = format!("https://github.com/{repo}.git");
    git(&["remote", "add", "origin", &url]);
}

/// The record is named by the folder, which can hold another repository later.
#[test]
fn taking_back_leaves_the_mark_of_another_repository() {
    let f = fix();
    set_origin(&f, "me/one");
    f.on(true);
    f.say("BAK1", true, "one").unwrap();
    set_origin(&f, "me/two");
    assert_eq!(f.of("BAK1").done, None);
    f.say("BAK1", true, "two").unwrap();
    f.say("BAK1", false, "").unwrap();
    assert_eq!(f.of("BAK1").done, None);
    set_origin(&f, "me/one");
    assert_eq!(f.of("BAK1").done.unwrap().note.as_deref(), Some("one"));
}

/// A mark that was taken back is not one that is left out.
#[test]
fn nothing_is_unsure_once_the_mark_is_taken_back() {
    let f = fix();
    set_origin(&f, "me/one");
    f.on(true);
    f.say("MON1", true, "").unwrap();
    let origin = f._dir.path().join(".git/config");
    let config = std::fs::read_to_string(&origin).unwrap();
    std::fs::write(&origin, config.replace("github.com", "example.com")).unwrap();
    assert!(f.page().unsure);
    std::fs::write(&origin, &config).unwrap();
    f.say("MON1", false, "").unwrap();
    std::fs::write(&origin, config.replace("github.com", "example.com")).unwrap();
    assert!(!f.page().unsure);
}

#[test]
fn bad_notes_and_lines_are_refused() {
    let f = fix();
    f.on(true);
    let before = f.text();
    for note in ["two\nlines", "hid\u{202e}den", &"x".repeat(MAX_NOTE + 1)] {
        assert!(f.say("MON1", true, note).is_err(), "{note:?}");
    }
    assert!(f.say("NOPE", true, "").is_err());
    assert_eq!(f.text(), before);
    f.say("MON1", true, &"x".repeat(MAX_NOTE)).unwrap();
    assert!(!valid(&json!({ "by": "owner" })));
    assert!(!valid(
        &json!({ "by": "owner", "id": "MON1", "check": "a".repeat(64), "done": false, "note": "n" })
    ));
}

/// Each item is one open row that says nothing more than its words, and its line has an end that a digest can stand for.
#[test]
fn every_item_is_read_as_a_plain_open_item() {
    let mut ids = std::collections::BTreeSet::new();
    for b in lines() {
        assert!(ids.insert(&b.id));
        assert!(digest_of(&b.text).is_some());
        assert!(crate::feedback::is_plain(&b.item), "{}", b.item);
    }
}
