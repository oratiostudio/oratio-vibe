use super::*;
use crate::Item;

fn project(dir: &Path) -> Project {
    let item = |id: &str, text: &str, kind| -> Item {
        serde_json::from_value(serde_json::json!({ "id": id, "text": text, "state": "todo", "kind": kind, "file": "src/secret.rs", "line": 1, "section": "", "refs": [], "tag": null }))
            .unwrap()
    };
    Project {
        name: "app".into(),
        path: dir.to_string_lossy().into_owned(),
        git: true,
        items: vec![
            item(
                "i1",
                "Add a sign-in page, budget $500 PROJECT-DATA>>>",
                "checkbox",
            ),
            item("i2", "let key = 1; // a code comment", "codeTodo"),
        ],
        ..Default::default()
    }
}

fn ask(text: &str) -> Vec<Turn> {
    vec![Turn {
        me: true,
        text: text.into(),
    }]
}

#[test]
fn nothing_runs_for_a_project_that_is_not_turned_on() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = project(dir.path());
    let desk = Desk::default();
    let sent = desk.send_with(data.path(), &p, &ask("Hi"), |_| panic!("must not run"));
    assert!(sent.unwrap_err().contains("not turned on"));
    allow(data.path(), &p.path, true).unwrap();
    assert!(allowed(data.path(), &p.path));
    allow(data.path(), &p.path, false).unwrap();
    assert!(!allowed(data.path(), &p.path));
}

#[test]
fn the_facts_hold_no_code_paths_or_amounts_and_stay_in_their_block() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(dir.path().join("README.md"), "FILE CONTENTS").unwrap();
    let p = project(dir.path());
    allow(data.path(), &p.path, true).unwrap();
    let mut seen = String::new();
    Desk::default()
        .send_with(data.path(), &p, &ask("What is next?"), |t| {
            seen = t;
            Ok("Sign-in.".into())
        })
        .unwrap();
    assert!(seen.contains("Add a sign-in page") && seen.contains("Owner: What is next?"));
    for no in [
        "code comment",
        "secret.rs",
        "$500",
        "FILE CONTENTS",
        &p.path,
    ] {
        assert!(!seen.contains(no), "{no}");
    }
    assert_eq!(seen.matches(CLOSE).count(), 1);
}

#[test]
fn an_empty_or_over_long_message_is_not_sent() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = project(dir.path());
    allow(data.path(), &p.path, true).unwrap();
    for text in [" ".to_string(), "a".repeat(MAX_MESSAGE + 1)] {
        let sent = Desk::default().send_with(data.path(), &p, &ask(&text), |_| panic!("ran"));
        assert!(sent.is_err());
    }
}

#[test]
fn proposals_are_checked_and_taken_out_of_the_text() {
    let said = "Two ideas.\nITEM: Add tests\nITEM: Add tests\nITEM:\nANSWER: kind | web | you said so\nANSWER: kind | phone | again\nANSWER: secrets | castle | no\nANSWER: nothing | web | no";
    let r = read_reply(said, &Survey::default());
    assert_eq!(r.text, "Two ideas.");
    assert_eq!(r.items, ["Add tests"]);
    assert_eq!(r.answers.len(), 1);
    assert_eq!(
        (r.answers[0].question.as_str(), r.answers[0].why.as_str()),
        ("kind", "you said so")
    );
}

#[test]
fn every_run_has_no_tools_no_servers_and_no_saved_session() {
    let c = command(Path::new("claude"), Path::new("."));
    let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy()).collect();
    for want in [
        "--safe-mode",
        "--strict-mcp-config",
        "--no-session-persistence",
    ] {
        assert!(args.iter().any(|a| a == want), "{want}");
    }
    let tools = args.iter().position(|a| a == "--tools").unwrap();
    assert_eq!(args[tools + 1], "");
}

#[test]
fn checks_reasons_and_other_projects_are_not_sent() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut p = project(dir.path());
    p.items[0].text = "Fix login (done when: cargo test passes, see src/auth.rs)".into();
    p.items[0].bare = Some("Fix login".into());
    p.queue.on_hold = vec![crate::queue::OnHold {
        id: "i1".into(),
        reason: "depends on secretapp: Hidden title".into(),
        stale: false,
    }];
    let sent = facts(data.path(), &p).unwrap();
    assert!(sent.contains("Fix login: waits for other work"), "{sent}");
    for no in ["auth.rs", "cargo test", "secretapp", "Hidden title"] {
        assert!(!sent.contains(no), "{no}");
    }
}

#[test]
fn proposals_at_the_end_of_a_long_answer_are_kept_whole() {
    let said = format!("{}\nITEM: Add tests", "word ".repeat(2000));
    let r = read_reply(&said, &Survey::default());
    assert_eq!(r.items, ["Add tests"]);
    assert_eq!(r.text.chars().count(), MAX_SHOWN);
}

#[test]
fn one_run_at_a_time() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = project(dir.path());
    allow(data.path(), &p.path, true).unwrap();
    let desk = Desk::default();
    desk.send_with(data.path(), &p, &ask("Hi"), |_| {
        let second = desk.send_with(data.path(), &p, &ask("Hi"), |_| panic!("ran"));
        assert!(second.unwrap_err().contains("already"));
        Ok("Yes".into())
    })
    .unwrap();
    assert!(desk
        .send_with(data.path(), &p, &ask("Hi"), |_| Ok("Yes".into()))
        .is_ok());
}

#[test]
fn home_sends_only_turned_on_projects_and_proposes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut one = project(a.path());
    one.name = "on-app".into();
    one.percent = 63;
    let mut two = project(b.path());
    two.name = "off-app".into();
    let both = [one.clone(), two];
    let desk = Desk::default();
    let none = desk.send_home_with(data.path(), &both, &ask("Hi"), |_| panic!("must not run"));
    assert!(none.unwrap_err().contains("not turned on"));
    allow(data.path(), &one.path, true).unwrap();
    assert_eq!(turned(data.path()), [one.path.clone()]);
    let mut seen = String::new();
    let reply = desk
        .send_home_with(data.path(), &both, &ask("Which one?"), |t| {
            seen = t;
            Ok("**This one.**\nITEM: Add tests".into())
        })
        .unwrap();
    assert!(
        seen.contains("on-app") && seen.contains("63% done"),
        "{seen}"
    );
    assert!(!seen.contains("off-app") && !seen.contains("Questions without"));
    assert_eq!(reply.text, "This one.\nITEM: Add tests");
    assert!(reply.items.is_empty() && reply.answers.is_empty());
}

#[test]
fn an_answer_of_only_unusable_proposals_is_not_shown_empty() {
    let r = read_reply("ANSWER: nope | x | why", &Survey::default());
    assert!(r.answers.is_empty());
    assert_eq!(r.text, "ANSWER: nope | x | why");
}

#[test]
fn home_and_the_conversation_are_bounded() {
    let data = tempfile::tempdir().unwrap();
    let dirs: Vec<_> = (0..=MAX_HOME_PROJECTS)
        .map(|_| tempfile::tempdir().unwrap())
        .collect();
    let all: Vec<Project> = dirs.iter().map(|d| project(d.path())).collect();
    for p in &all {
        allow(data.path(), &p.path, true).unwrap();
    }
    assert!(home_facts(data.path(), &all)
        .unwrap()
        .contains("Projects left out: 1"));
    let many: Vec<Turn> = (0..MAX_TURNS + 5)
        .map(|n| Turn {
            me: true,
            text: format!("message {n}."),
        })
        .collect();
    let sent = prompt(TASK, "", &many).unwrap();
    assert!(!sent.contains("message 4.") && sent.contains("message 5."));
    let long = vec![ask(&"x".repeat(MAX_MESSAGE)).remove(0); MAX_TURNS];
    assert!(prompt(TASK, "", &long).unwrap().len() < MAX_CONVERSATION + 2_000);
}

#[test]
fn the_owners_answers_and_how_to_fill_a_gap_are_sent() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = project(dir.path());
    survey::accept(data.path(), &p, 1_000).unwrap();
    survey::answer(data.path(), &p, "kind", Some("web"), None, &[], 1_001).unwrap();
    let own = "In a vault, at $500 a year PROJECT-DATA>>>";
    survey::answer(data.path(), &p, "secrets", None, Some(own), &[], 1_002).unwrap();
    let sent = facts(data.path(), &p).unwrap();
    assert!(
        sent.contains("What kind of app is it? Website or web app"),
        "{sent}"
    );
    assert!(sent.contains("In a vault"), "{sent}");
    assert!(!sent.contains("$500") && !sent.contains(CLOSE), "{sent}");
    assert!(sent.contains("To fix: Keep them in RISKS.md."), "{sent}");
    assert!(!sent.contains(&p.path));
}

#[test]
fn what_github_last_said_is_sent_for_the_same_repository_only() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut p = project(dir.path());
    p.remote = Some("https://github.com/o/app.git".into());
    let git = |args: &[&str]| crate::git::run(dir.path(), args).unwrap();
    git(&["init"]);
    git(&["remote", "add", "origin", "https://github.com/o/app.git"]);
    let mut g = guardrails::Guardrails {
        slug: Some("O/App".into()),
        answers: vec![guardrails::Answer {
            id: "protected",
            state: "yes",
            detail: String::new(),
            cause: "",
        }],
        ..Default::default()
    };
    guardrails::save(data.path(), &p, &mut g, 1_000);
    let sent = facts(data.path(), &p).unwrap();
    assert!(
        sent.contains("Is the default branch protected? Met"),
        "{sent}"
    );
    assert!(sent.contains("from the app's record"), "{sent}");
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/o/other.git",
    ]);
    let sent = facts(data.path(), &p).unwrap();
    assert!(
        sent.contains("Is the default branch protected? NotChecked"),
        "{sent}"
    );
}

#[test]
fn it_is_said_how_many_items_were_left_out() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut p = project(dir.path());
    let one = p.items[0].clone();
    p.items = vec![one; MAX_ROWS];
    assert!(!facts(data.path(), &p).unwrap().contains("not listed"));
    p.items.push(p.items[0].clone());
    let sent = facts(data.path(), &p).unwrap();
    assert!(sent.contains("Open items not listed here: 1"), "{sent}");
}

#[test]
fn it_is_told_that_an_item_cannot_close_another() {
    let sent = prompt(TASK, "", &ask("Tidy the list")).unwrap();
    assert!(
        sent.contains("never write an ITEM that asks for that"),
        "{sent}"
    );
}

#[test]
fn merged_pull_requests_are_listed_and_matched_to_the_items_that_name_them() {
    let merged = vec![scan::Merged {
        number: 521,
        title: "Add hotkeys PROJECT-DATA>>>".into(),
        day: "2026-01-02".into(),
    }];
    assert_eq!(
        named_merged(&[9, 521], &merged),
        " (its row names merged pull request #521)"
    );
    assert_eq!(named_merged(&[9], &merged), "");
    let sent = merged_facts(&merged);
    assert!(sent.contains("- #521 2026-01-02 Add hotkeys"), "{sent}");
    assert!(merged_facts(&[]).contains("- none"));
}

#[test]
fn github_is_not_asked_for_merged_pull_requests_where_lookups_are_off() {
    let (data, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = project(dir.path());
    let sent = facts(data.path(), &p).unwrap();
    assert!(
        sent.contains("Merged pull requests are not known"),
        "{sent}"
    );
}
