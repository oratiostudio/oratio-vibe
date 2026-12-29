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
    fn say(&self, id: &str, note: &str) -> Result<(), String> {
        mark(self.data.path(), &self.p, id, note, NOW)
    }
    fn take(&self, id: &str, seq: u64) {
        take_back(self.data.path(), &self.p, id, seq, NOW).unwrap()
    }
    /// Take back what the page shows.
    fn undo(&self, id: &str) {
        let line = self.of(id);
        let seq = line.done.map(|d| d.seq).or(line.earlier).unwrap();
        self.take(id, seq)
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
    assert!(f.say("MON1", "").unwrap_err().contains("off"));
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
    assert!(page
        .lines
        .iter()
        .all(|l| l.done.is_none() && l.earlier.is_none()));
}

#[test]
fn a_mark_holds_with_its_note_and_is_taken_back() {
    let f = fix();
    f.on(true);
    f.say("BAK1", "  every night  ").unwrap();
    let done = f.of("BAK1").done.unwrap();
    assert_eq!(done.note.as_deref(), Some("every night"));
    let before = f.text();
    f.say("BAK1", "every night").unwrap();
    assert_eq!(f.text(), before);
    f.say("BAK1", "").unwrap();
    assert_eq!(f.of("BAK1").done.unwrap().note, None);
    // off keeps the marks, on shows them again
    f.on(false);
    assert!(f.page().lines.is_empty());
    f.on(true);
    assert!(f.of("BAK1").done.is_some());
    // a later mark takes the place of the earlier one, so one take back is enough
    f.undo("BAK1");
    assert_eq!(f.of("BAK1").done, None);
    let before = f.text();
    f.take("BAK1", 2);
    f.take("BAK1", 3);
    f.take("INC1", 3);
    f.take("BAK1", 99);
    assert_eq!(f.text(), before, "nothing to take back");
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
    f.say("MON2", "").unwrap();
    let digest = digest_of(&f.of("MON2").text).unwrap();
    std::fs::write(f.file(), f.text().replace(&digest, &"a".repeat(64))).unwrap();
    let line = f.of("MON2");
    assert_eq!((line.done, line.earlier), (None, Some(2)));
    // it can be taken back without marking the new words first
    f.undo("MON2");
    assert_eq!(f.of("MON2").earlier, None);
}

#[test]
fn a_mark_for_another_repository_is_left_out() {
    let f = fix();
    f.on(true);
    f.say("INC2", "").unwrap();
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
    f.say("BAK1", "one").unwrap();
    set_origin(&f, "me/two");
    assert_eq!(f.of("BAK1").done, None);
    f.say("BAK1", "two").unwrap();
    // the page showed me/one's mark, and origin moved before the click: that mark is the one taken back
    set_origin(&f, "me/one");
    let shown = f.of("BAK1").done.unwrap().seq;
    set_origin(&f, "me/two");
    f.take("BAK1", shown);
    assert_eq!(f.of("BAK1").done.unwrap().note.as_deref(), Some("two"));
    set_origin(&f, "me/one");
    assert_eq!(f.of("BAK1").done, None);
}

/// A mark that was made while git gave no address takes the place of the earlier one, so that taking it back leaves nothing.
#[test]
fn nothing_is_unsure_once_the_mark_is_taken_back() {
    let f = fix();
    set_origin(&f, "me/one");
    f.on(true);
    f.say("MON1", "").unwrap();
    let origin = f._dir.path().join(".git/config");
    let config = std::fs::read_to_string(&origin).unwrap();
    let gone = config.replace("github.com", "example.com");
    std::fs::write(&origin, &gone).unwrap();
    assert!(f.page().unsure);
    f.say("MON1", "").unwrap();
    std::fs::write(&origin, &config).unwrap();
    f.undo("MON1");
    assert_eq!(f.of("MON1").done, None);
    std::fs::write(&origin, &gone).unwrap();
    assert!(!f.page().unsure);
}

#[test]
fn bad_notes_and_lines_are_refused() {
    let f = fix();
    f.on(true);
    let before = f.text();
    for note in ["two\nlines", "hid\u{202e}den", &"x".repeat(MAX_NOTE + 1)] {
        assert!(f.say("MON1", note).is_err(), "{note:?}");
    }
    assert!(f.say("NOPE", "").is_err());
    assert_eq!(f.text(), before);
    f.say("MON1", &"x".repeat(MAX_NOTE)).unwrap();
    assert!(!valid(&json!({ "by": "owner" })));
    assert!(!valid(
        &json!({ "by": "owner", "id": "MON1", "takes": 1, "note": "n" })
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
