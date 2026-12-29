use super::*;
use crate::goals::Goal;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    dir: tempfile::TempDir,
    p: Project,
}

fn goal(id: &str, check: Option<&str>) -> Goal {
    Goal {
        id: id.into(),
        text: "Bread on time".into(),
        check: check.map(String::from),
        file: "GOALS.md".into(),
        line: 1,
    }
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project {
        path: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    p.goals.list = vec![
        goal("G1", Some("nine of ten")),
        goal("G2", None),
        goal("G3", Some("a check cut…")),
    ];
    Fix {
        data: tempfile::tempdir().unwrap(),
        dir,
        p,
    }
}

impl Fix {
    fn say(&self, id: &str, value: &str) -> Result<(), String> {
        record(self.data.path(), &self.p, id, value, NOW)
    }
    fn take(&self, id: &str, seq: u64) {
        take_back(self.data.path(), &self.p, id, seq, NOW).unwrap()
    }
    fn of(&self, id: &str) -> Vec<(u64, String, bool)> {
        let all = read(self.data.path(), &self.p).unwrap();
        let mine = all.goals.get(id).into_iter().flatten();
        mine.map(|v| (v.seq, v.value.clone(), v.changed)).collect()
    }
    fn text(&self) -> String {
        let file = record::record_file(self.data.path(), &self.p);
        std::fs::read_to_string(file).unwrap_or_default()
    }
}

fn v(seq: u64, value: &str, changed: bool) -> (u64, String, bool) {
    (seq, value.into(), changed)
}

#[test]
fn values_are_kept_newest_first_and_taken_back_one_by_one() {
    let f = fix();
    assert_eq!(read(f.data.path(), &f.p).unwrap(), Results::default());
    f.say("G1", "  7 of 10 \t").unwrap();
    f.say("G1", "8 of 10").unwrap();
    assert_eq!(f.of("G1"), [v(2, "8 of 10", false), v(1, "7 of 10", false)]);
    f.take("G1", 2);
    assert_eq!(f.of("G1"), [v(1, "7 of 10", false)]);
    // nothing to take: taken already, another goal's, or not there
    let before = f.text();
    f.take("G1", 2);
    f.take("G2", 1);
    f.take("G1", 99);
    assert_eq!(f.text(), before);
    // the line of a value that was taken back stays, and the record reads as whole
    assert_eq!(before.lines().count(), 3);
    assert!(before.contains("8 of 10"));
    let file = record::record_file(f.data.path(), &f.p);
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    assert_eq!((log.events.len(), log.unknown), (3, 0), "{file:?}");
    assert!(log.damaged.is_empty());
    // no words of the check, and nothing written into the project
    assert!(!before.contains("nine of ten"));
    assert_eq!(std::fs::read_dir(f.dir.path()).unwrap().count(), 0);
}

#[test]
fn a_value_is_for_the_words_of_the_check() {
    let mut f = fix();
    f.say("G1", "7").unwrap();
    f.p.goals.list[0].check = Some("ten of ten".into());
    assert_eq!(f.of("G1"), [v(1, "7", true)]);
    f.say("G1", "10").unwrap();
    assert_eq!(f.of("G1"), [v(2, "10", false), v(1, "7", true)]);
    f.p.goals.list[0].check = None;
    assert_eq!(f.of("G1"), [v(2, "10", true), v(1, "7", true)]);
    // an old value can still be taken back
    f.take("G1", 1);
    assert_eq!(f.of("G1"), [v(2, "10", true)]);
}

#[test]
fn only_one_short_line_against_a_whole_check_is_recorded() {
    let f = fix();
    let long = "x".repeat(MAX_VALUE + 1);
    for bad in [
        "",
        "  ",
        "\u{fe0f}",
        "a\nb",
        "a\u{2028}b",
        "a\u{202e}b",
        long.as_str(),
    ] {
        assert!(f.say("G1", bad).is_err(), "{bad:?}");
    }
    for goal in ["G2", "G3", "G9"] {
        assert!(f.say(goal, "7").is_err(), "{goal}");
    }
    assert_eq!(f.text(), "");
    f.say("G1", &"é".repeat(MAX_VALUE)).unwrap();
    f.say("G1", "9 of 10 ✔\u{fe0f}").unwrap();
}

#[test]
fn values_of_another_repository_are_not_shown() {
    let f = fix();
    f.say("G1", "7").unwrap();
    let file = record::record_file(f.data.path(), &f.p);
    let text = f.text().replace("\"repo\":null", "\"repo\":\"o/other\"");
    std::fs::write(file, text).unwrap();
    let all = read(f.data.path(), &f.p).unwrap();
    assert!(all.goals.is_empty() && all.unsure);
    // taking back asks git nothing, and then there is nothing left to be unsure about
    f.take("G1", 1);
    assert_eq!(read(f.data.path(), &f.p).unwrap(), Results::default());
}

#[test]
fn a_line_that_says_neither_or_both_is_not_read() {
    let hex = "a".repeat(64);
    let ok = |d: Value| valid(&d);
    assert!(ok(
        json!({"by": "owner", "goal": "G1", "check": hex, "value": "7"})
    ));
    assert!(ok(json!({"by": "owner", "goal": "G1", "takes": 1})));
    for bad in [
        json!({"by": "owner", "goal": "G1"}),
        json!({"by": "owner", "goal": "", "takes": 1}),
        json!({"by": "owner", "goal": "G1", "value": "7"}),
        json!({"by": "owner", "goal": "G1", "check": "short", "value": "7"}),
        json!({"by": "owner", "goal": "G1", "check": hex, "value": "a\nb"}),
        json!({"by": "owner", "goal": "G1", "check": hex, "value": "7", "takes": 1}),
    ] {
        assert!(!ok(bad.clone()), "{bad}");
    }
}
