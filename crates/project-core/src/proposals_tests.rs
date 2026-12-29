use super::*;
use crate::manifest::Visibility;

const NOW: i64 = 1_798_000_000;

fn project(dir: &Path, seen: Visibility) -> Project {
    std::fs::create_dir_all(dir).unwrap();
    Project {
        name: "bakery".into(),
        path: dir.to_string_lossy().into_owned(),
        github_visibility: seen,
        ..Project::default()
    }
}

/// A data folder with the switch on, and a public project beside it.
fn on() -> (tempfile::TempDir, PathBuf, Project) {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    allow(&data, true).unwrap();
    let p = project(&t.path().join("bakery"), Visibility::Public);
    (t, data, p)
}

fn decision(text: &str, answer: Option<&str>) -> Proposed {
    Proposed {
        kind: LogKind::Decision,
        text: text.into(),
        answer: answer.map(String::from),
    }
}

fn risk(text: &str) -> Proposed {
    Proposed {
        kind: LogKind::Risk,
        text: text.into(),
        answer: None,
    }
}

#[test]
fn nothing_is_written_while_the_switch_is_off() {
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    let p = project(&t.path().join("bakery"), Visibility::Public);
    let refused = || {
        let e = propose(&data, &p, &risk("The oven breaks"), NOW).unwrap_err();
        assert!(e.contains("has not allowed"), "{e}");
    };
    refused();
    assert!(!data.exists());
    // the switch for drafts is another one
    ai_drafts::allow(&data, true).unwrap();
    refused();
    std::fs::write(switch_file(&data), r#"{"v":1,"on":"yes"}"#).unwrap();
    refused();
    allow(&data, true).unwrap();
    propose(&data, &p, &risk("The oven breaks"), NOW).unwrap();
    allow(&data, false).unwrap();
    refused();
    assert_eq!(all(&data).unwrap().len(), 1, "what is there stays");
}

#[test]
fn a_proposal_waits_for_the_owner_and_is_in_nothing_else() {
    let (_t, data, p) = on();
    let root = PathBuf::from(&p.path);
    let new = decision("Which\ndatabase?\u{200b}", Some("SQLite, it is one file"));
    let v = propose(&data, &p, &new, NOW).unwrap();
    assert!(v["note"].as_str().unwrap().contains("counts as nothing"));
    assert!(!v.to_string().contains("SQLite"));
    let mine = list(&data, &root).unwrap();
    assert_eq!(mine[0].text, "Which database?");
    assert_eq!(mine[0].answer.as_deref(), Some("SQLite, it is one file"));
    // the same again is the same one
    assert_eq!(propose(&data, &p, &new, NOW + 5).unwrap(), v);
    assert_eq!(list(&data, &root).unwrap(), mine);
    // nothing in the project, and neither its log nor its brief knows of it
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::create_dir(root.join(".git")).unwrap();
    let seen = crate::scan_project(&p.path, &crate::ScanOptions { use_gh: false }).unwrap();
    assert!(!serde_json::to_string(&seen).unwrap().contains("SQLite"));
    let brief = crate::brief::of_project(&seen);
    assert!(!serde_json::to_string(&brief).unwrap().contains("SQLite"));
    remove(&data, &mine[0].id).unwrap();
    assert!(list(&data, &root).unwrap().is_empty());
}

#[test]
fn a_repository_that_is_not_public_needs_its_share_switch() {
    let (t, data, _) = on();
    for seen in [
        Visibility::Private,
        Visibility::Internal,
        Visibility::Unknown,
    ] {
        let mut p = project(&t.path().join("closed"), seen);
        let e = propose(&data, &p, &risk("The oven breaks"), NOW).unwrap_err();
        assert!(e.contains("share private items"), "{seen:?}: {e}");
        assert!(all(&data).unwrap().is_empty());
        crate::exposure::set_share(&data, &p.path, true).unwrap();
        crate::share::apply(std::slice::from_mut(&mut p), Some(&data));
        propose(&data, &p, &risk("The oven breaks"), NOW).unwrap();
        crate::exposure::set_share(&data, &p.path, false).unwrap();
        crate::share::apply(std::slice::from_mut(&mut p), Some(&data));
        assert!(propose(&data, &p, &risk("Another"), NOW).is_err());
        remove(&data, &all(&data).unwrap()[0].id).unwrap();
    }
    // the project's own file says private, whatever GitHub said at the scan
    let p = project(&t.path().join("says"), Visibility::Public);
    let own = Path::new(&p.path).join(".agentic");
    std::fs::create_dir(&own).unwrap();
    std::fs::write(
        own.join("project.toml"),
        "schema = 1\nvisibility = \"private\"\n",
    )
    .unwrap();
    assert!(propose(&data, &p, &risk("The oven breaks"), NOW).is_err());
    let mut p = project(&t.path().join("far"), Visibility::Public);
    p.remote_only = true;
    let e = propose(&data, &p, &risk("The oven breaks"), NOW).unwrap_err();
    assert!(e.contains("not checked out"), "{e}");
}

#[test]
fn text_and_number_are_limited() {
    let (t, data, p) = on();
    let no = |new: Proposed| assert!(propose(&data, &p, &new, NOW).is_err(), "{new:?}");
    no(decision("Which database?", None));
    no(decision("Which database?", Some(" \u{200b}\n")));
    no(decision(&"x".repeat(MAX_TEXT + 1), Some("a")));
    no(decision("a", Some(&"x".repeat(MAX_ANSWER + 1))));
    no(risk(" "));
    assert!(!file(&data).exists());
    for given in [
        r#"{"kind":"note","text":"a"}"#,
        r#"{"kind":"risk"}"#,
        r#"{"kind":"risk","text":"a","owner":"me"}"#,
    ] {
        assert!(serde_json::from_str::<Proposed>(given).is_err(), "{given}");
    }
    for n in 0..MAX_OPEN {
        propose(&data, &p, &risk(&format!("Risk {n}")), NOW).unwrap();
    }
    let e = propose(&data, &p, &risk("One more"), NOW).unwrap_err();
    assert!(e.contains("in this project"), "{e}");
    propose(&data, &p, &risk("Risk 3"), NOW).unwrap();
    for at in 1..MAX_ALL / MAX_OPEN {
        let p = project(&t.path().join(format!("p{at}")), Visibility::Public);
        for n in 0..MAX_OPEN {
            propose(&data, &p, &risk(&format!("Risk {n}")), NOW).unwrap();
        }
    }
    let last = project(&t.path().join("last"), Visibility::Public);
    assert!(propose(&data, &last, &risk("One more"), NOW).is_err());
    assert_eq!(all(&data).unwrap().len(), MAX_ALL);
}

#[test]
fn an_unreadable_file_is_never_written_over() {
    let (_t, data, p) = on();
    for bad in ["{", r#"{"v":2,"proposals":[]}"#] {
        std::fs::write(file(&data), bad).unwrap();
        assert!(propose(&data, &p, &risk("The oven breaks"), NOW).is_err());
        assert!(remove(&data, "x").is_err());
        assert_eq!(std::fs::read_to_string(file(&data)).unwrap(), bad);
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_file_is_refused() {
    let (t, data, p) = on();
    let other = t.path().join("other.json");
    std::fs::write(&other, r#"{"v":1,"proposals":[]}"#).unwrap();
    std::os::unix::fs::symlink(&other, file(&data)).unwrap();
    assert!(propose(&data, &p, &risk("The oven breaks"), NOW).is_err());
    assert_eq!(
        std::fs::read_to_string(&other).unwrap(),
        r#"{"v":1,"proposals":[]}"#
    );
    std::fs::remove_file(file(&data)).unwrap();
    std::fs::write(&other, r#"{"v":1,"on":true}"#).unwrap();
    std::fs::remove_file(switch_file(&data)).unwrap();
    std::os::unix::fs::symlink(&other, switch_file(&data)).unwrap();
    assert!(!allowed(&data));
}

/// The rows that `proposalRow` in src/lib/proposals.ts copies, as its test has them.
#[test]
fn a_copied_row_is_read_as_one_row_of_the_log() {
    // under the headings of the files that the app creates
    let own = |kind: &str| {
        let text = include_str!("project_draft.rs");
        let at = text.find(&format!("| ID | Date | {kind} |")).unwrap();
        text[at..].split_once("\\n").unwrap().0.to_string() + "\n|---|---|---|---|---|---|\n"
    };
    let table = own("Question")
        + "|  | 2026-12-28 | A \\| B \\\\\\| C? | x < /table> \\| y | owner | Decided |\n";
    let d = crate::decisions::parse("DECISIONS.md", &table, LogKind::Decision);
    assert_eq!(d.len(), 1);
    // GitHub shows a doubled backslash as one; the app's own log shows both
    assert_eq!(d[0].text, "A | B \\\\| C?");
    assert_eq!(d[0].state, crate::decisions::LogState::Closed);
    assert_eq!(d[0].by.as_deref(), Some("owner"));
    let table = own("Risk") + "|  | 2026-12-28 | The oven breaks |  |  | open |\n";
    let r = crate::decisions::parse("RISKS.md", &table, LogKind::Risk);
    assert_eq!((r.len(), &r[0].answer), (1, &None));
    assert_eq!(r[0].state, crate::decisions::LogState::Open);
}
