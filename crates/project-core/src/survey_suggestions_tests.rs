use super::*;
use crate::manifest::Visibility;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    p: Project,
    _dir: tempfile::TempDir,
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    let p = Project {
        name: "app".into(),
        path: dir.path().to_string_lossy().into_owned(),
        git: true,
        github_visibility: Visibility::Public,
        ..Default::default()
    };
    Fix {
        data: tempfile::tempdir().unwrap(),
        p,
        _dir: dir,
    }
}

impl Fix {
    fn suggest(&self, question: &str, choice: &str) -> Result<Value, String> {
        suggest(self.data.path(), &self.p, &new(question, choice))
    }
    fn waiting(&self) -> Vec<Waiting> {
        waiting(self.data.path(), &self.p).unwrap()
    }
    fn answers(&self) -> Survey {
        survey::read(self.data.path(), &self.p).unwrap()
    }
}

fn new(question: &str, choice: &str) -> New {
    New {
        project: "app".into(),
        question: question.into(),
        choice: Some(choice.into()),
        text: None,
        names: vec![],
        why: Some("package.json lists react".into()),
    }
}

#[test]
fn nothing_is_saved_without_the_switch_or_for_a_closed_repository() {
    let mut f = fix();
    assert!(f
        .suggest("kind", "web")
        .unwrap_err()
        .contains("not allowed"));
    assert!(!file(f.data.path()).exists());
    allow(f.data.path(), true).unwrap();
    f.p.github_visibility = Visibility::Unknown;
    assert!(f.suggest("kind", "web").unwrap_err().contains("withheld"));
    assert!(!file(f.data.path()).exists());
}

#[test]
fn a_suggestion_needs_a_reason_and_a_fitting_answer() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    let mut n = new("kind", "web");
    n.why = None;
    assert!(suggest(f.data.path(), &f.p, &n)
        .unwrap_err()
        .contains("why"));
    assert!(f.suggest("kind", "castle").is_err());
    assert!(f.suggest("purpose", "web").is_err());
    // asked only once it is known that data is kept
    assert!(f.suggest("dataCare", "provider").is_err());
}

#[test]
fn a_suggestion_answers_nothing_until_the_owner_confirms_it() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    f.suggest("data", "personal").unwrap();
    f.suggest("dataCare", "provider").unwrap();
    let v = f.suggest("kind", "web").unwrap();
    assert!(v["open"].as_array().unwrap().contains(&json!("secrets")));
    assert!(f.answers().answers.is_empty());
    let shown = f.waiting();
    let order: Vec<&str> = shown.iter().map(|w| w.question.as_str()).collect();
    assert_eq!(order, ["kind", "data", "dataCare"]);
    assert_eq!(shown[0].why, "package.json lists react");

    // the notice still comes first
    assert!(confirm(f.data.path(), &f.p, &shown, NOW).is_err());
    survey::accept(f.data.path(), &f.p, NOW).unwrap();
    let s = confirm(f.data.path(), &f.p, &shown, NOW).unwrap();
    assert_eq!(s.answers.len(), 3);
    assert!(s.answers.values().all(|a| a.suggested));
    assert!(f.waiting().is_empty());
}

#[test]
fn what_changed_since_it_was_shown_is_not_confirmed() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    survey::accept(f.data.path(), &f.p, NOW).unwrap();
    f.suggest("kind", "web").unwrap();
    let shown = f.waiting();
    f.suggest("kind", "phone").unwrap();
    assert!(confirm(f.data.path(), &f.p, &shown, NOW)
        .unwrap_err()
        .contains("changed"));
    assert!(confirm(f.data.path(), &f.p, &[], NOW).is_err());
    assert!(f.answers().answers.is_empty());
}

#[test]
fn the_owners_answer_is_never_suggested_over() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    f.suggest("kind", "web").unwrap();
    survey::accept(f.data.path(), &f.p, NOW).unwrap();
    survey::answer(f.data.path(), &f.p, "kind", Some("phone"), None, &[], NOW).unwrap();
    assert!(f.waiting().is_empty());
    assert!(f.suggest("kind", "web").unwrap_err().contains("answered"));
}

#[test]
fn only_what_was_shown_is_confirmed_and_then_takes_no_place() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    survey::accept(f.data.path(), &f.p, NOW).unwrap();
    f.suggest("kind", "web").unwrap();
    let shown = f.waiting();
    f.suggest("data", "none").unwrap();
    let s = confirm(f.data.path(), &f.p, &shown, NOW).unwrap();
    assert_eq!(s.answers.keys().collect::<Vec<_>>(), ["kind"]);
    assert_eq!(f.waiting()[0].question, "data");
    confirm(f.data.path(), &f.p, &f.waiting(), NOW).unwrap();
    assert!(all(f.data.path()).unwrap().is_empty());
}

#[test]
fn a_folder_that_holds_another_repository_starts_afresh() {
    let f = fix();
    allow(f.data.path(), true).unwrap();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(&f.p.path)
            .status()
            .unwrap();
        assert!(done.success());
    };
    git(&["remote", "add", "origin", "https://github.com/a/one.git"]);
    f.suggest("kind", "web").unwrap();
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/a/two.git",
    ]);
    assert!(f.waiting().is_empty());
    f.suggest("data", "none").unwrap();
    assert_eq!(f.waiting().len(), 1);
}

#[test]
fn nothing_is_suggested_for_a_project_that_is_not_checked_out() {
    let mut f = fix();
    allow(f.data.path(), true).unwrap();
    f.p.remote_only = true;
    assert!(f
        .suggest("kind", "web")
        .unwrap_err()
        .contains("checked out"));
}
