use super::*;
use crate::goals::Goal;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    _dir: tempfile::TempDir,
    p: Project,
}

/// A project with these tracker rows and one goal.
fn fix(md: &str, goal_check: Option<&str>) -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project {
        path: dir.path().to_string_lossy().into_owned(),
        items: items(md),
        ..Default::default()
    };
    p.goals.list = vec![Goal {
        id: "G1".into(),
        text: "Bread on time".into(),
        check: goal_check.map(String::from),
        file: "GOALS.md".into(),
        line: 1,
    }];
    Fix {
        data: tempfile::tempdir().unwrap(),
        _dir: dir,
        p,
    }
}

fn items(md: &str) -> Vec<crate::Item> {
    let role = crate::parse::role_for("ROADMAP.md").unwrap();
    let mut all = crate::parse::parse_markdown("ROADMAP.md", md, &role);
    // as a scan gives them
    for (n, i) in all.iter_mut().enumerate() {
        i.id = format!("i{n}");
    }
    all
}

impl Fix {
    fn item(&self, at: usize) -> String {
        self.p.items[at].id.clone()
    }
    fn say(&self, on: On, id: &str, result: Option<Verdict>) -> Result<(), String> {
        mark(self.data.path(), &self.p, on, id, result, NOW)
    }
    fn marks(&self) -> Marks {
        read(self.data.path(), &self.p).unwrap()
    }
    fn lines(&self) -> Vec<String> {
        let file = record::record_file(self.data.path(), &self.p);
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines().map(String::from).collect()
    }
}

fn pass() -> Mark {
    Mark::Pass {
        at: crate::handoff::iso_utc(NOW),
    }
}
fn fail() -> Mark {
    Mark::Fail {
        at: crate::handoff::iso_utc(NOW),
    }
}

const TWO: &str =
    "- [x] A1 Bake (done when: it rises)\n- [ ] Sell bread (done when: one is sold)\n";

#[test]
fn items_and_goals_are_marked_and_the_last_mark_stands() {
    let f = fix(TWO, Some("nine of ten"));
    assert_eq!(f.marks(), Marks::default());
    f.say(On::Item, &f.item(0), Some(Verdict::Pass)).unwrap();
    f.say(On::Item, &f.item(1), Some(Verdict::Pass)).unwrap();
    f.say(On::Item, &f.item(1), Some(Verdict::Fail)).unwrap();
    f.say(On::Goal, "G1", Some(Verdict::Fail)).unwrap();
    let m = f.marks();
    assert_eq!(m.items[&f.item(0)], pass());
    assert_eq!(m.items[&f.item(1)], fail());
    assert_eq!(m.goals["G1"], fail());
    // the same again adds nothing
    f.say(On::Goal, "G1", Some(Verdict::Fail)).unwrap();
    assert_eq!(f.lines().len(), 4);
    f.say(On::Goal, "G1", None).unwrap();
    f.say(On::Goal, "G1", None).unwrap();
    assert!(f.marks().goals.is_empty());
    assert_eq!(f.lines().len(), 5);
}

#[test]
fn a_changed_check_has_to_be_tried_again() {
    let mut f = fix(TWO, Some("nine of ten"));
    f.say(On::Item, &f.item(0), Some(Verdict::Pass)).unwrap();
    f.say(On::Goal, "G1", Some(Verdict::Pass)).unwrap();
    // other words around the check change nothing
    f.p.items = items("- [x] A1 Bake bread (done when: it rises)\n");
    assert_eq!(f.marks().items[&f.item(0)], pass());
    f.p.items = items("- [x] A1 Bake (done when: it rises twice)\n");
    f.p.goals.list[0].check = Some("all of them".into());
    assert_eq!(f.marks().items[&f.item(0)], Mark::Changed);
    assert_eq!(f.marks().goals["G1"], Mark::Changed);
    f.say(On::Item, &f.item(0), Some(Verdict::Fail)).unwrap();
    assert_eq!(f.marks().items[&f.item(0)], fail());
    // a check that is gone has nothing to mark
    f.p.goals.list[0].check = None;
    assert!(f.marks().goals.is_empty());
}

#[test]
fn only_a_check_that_is_shown_whole_can_be_marked() {
    let long = "x".repeat(400);
    let f = fix(
        &format!("- [ ] A1 Bake\n- [ ] A2 Sell (done when: {long})\n"),
        None,
    );
    assert!(f.p.items[1].done_when.as_ref().unwrap().ends_with('…'));
    for (on, id) in [
        (On::Item, f.item(0)),
        (On::Item, f.item(1)),
        (On::Goal, "G1".into()),
        (On::Goal, f.item(1)),
        (On::Item, "nothing".into()),
    ] {
        assert!(f.say(on, &id, Some(Verdict::Pass)).is_err(), "{id}");
    }
    assert!(f.lines().is_empty());
}

#[test]
fn the_record_keeps_no_words_and_the_project_gets_no_file() {
    let f = fix(TWO, Some("nine of ten"));
    f.say(On::Item, &f.item(0), Some(Verdict::Pass)).unwrap();
    f.say(On::Goal, "G1", Some(Verdict::Fail)).unwrap();
    let all = f.lines().join("\n");
    for word in ["rises", "Bake", "nine", "Bread"] {
        assert!(!all.contains(word), "{word}");
    }
    assert!(all.contains("\"id\":\"A1\""));
    assert_eq!(std::fs::read_dir(&f.p.path).unwrap().count(), 0);
}

#[test]
fn a_mark_of_another_repository_in_the_same_folder_does_not_count() {
    let f = fix(TWO, None);
    f.say(On::Item, &f.item(0), Some(Verdict::Pass)).unwrap();
    let git = |args: &[&str]| crate::git::run(Path::new(&f.p.path), args).unwrap();
    git(&["init"]);
    git(&["remote", "add", "origin", "https://github.com/a/bread.git"]);
    // from before the folder had an address
    assert_eq!(f.marks().items[&f.item(0)], pass());
    f.say(On::Item, &f.item(1), Some(Verdict::Pass)).unwrap();
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/a/cake.git",
    ]);
    assert_eq!(f.marks().items.get(&f.item(1)), None);
    assert!(!f.marks().unsure);
    // no address: it is said that marks are left out
    git(&["remote", "remove", "origin"]);
    assert!(f.marks().unsure);
    assert_eq!(f.marks().items.get(&f.item(1)), None);
}

#[test]
fn rows_with_one_id_and_other_checks_have_their_own_marks() {
    let mut f = fix(
        "- [x] C1 Export (done when: it opens)\n- [x] C1 Import (done when: ten rows load)\n",
        None,
    );
    f.say(On::Item, &f.item(0), Some(Verdict::Pass)).unwrap();
    assert_eq!(f.marks().items.get(&f.item(1)), None);
    f.say(On::Item, &f.item(1), Some(Verdict::Fail)).unwrap();
    assert_eq!(f.marks().items[&f.item(0)], pass());
    assert_eq!(f.marks().items[&f.item(1)], fail());
    f.p.items.remove(0);
    f.p.items[0].done_when = Some("all rows load".into());
    assert_eq!(f.marks().items[&f.item(0)], Mark::Changed);
}

/// The form that `fixText` in `src/lib/tryIt.ts` gives.
#[test]
fn the_new_item_for_a_fail_is_read_as_open_work_with_the_check() {
    let new = items(
        "- [ ] Fix A1 \"Bake\": it failed its check on 2026-12-28 (done when: it rises)\n- [ ] Fix A2 \"Sell\": it failed its check on 2026-12-28\n",
    );
    // so that a run of one does not claim the other
    let slug = |n: usize| crate::queue::job_slug(new[n].title());
    assert_ne!(slug(0), slug(1));
    assert_eq!(new[0].state, crate::State::Todo);
    assert_eq!(new[0].done_when.as_deref(), Some("it rises"));
    assert_eq!(new[0].row_id, None);
}

#[test]
fn a_damaged_line_is_not_a_mark() {
    let good =
        json!({"by": "owner", "on": "item", "id": "A1", "check": "a".repeat(64), "result": "pass"});
    assert!(valid(&good));
    for (key, bad) in [
        ("check", json!("abc")),
        ("id", json!("")),
        ("on", json!("branch")),
        ("result", json!("maybe")),
    ] {
        let mut line = good.clone();
        line[key] = bad;
        assert!(!valid(&line), "{key}");
    }
}
