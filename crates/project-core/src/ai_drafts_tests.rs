use super::*;
use crate::manifest::Visibility;
use crate::readiness::Need;

const NOW: i64 = 1_798_000_000;

fn on() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    allow(d.path(), true).unwrap();
    d
}

fn begin(d: &Path) -> String {
    let v = start(d, "Bakery", NOW).unwrap();
    v["draft"].as_str().unwrap().into()
}

fn say(id: &str, q: &str, choice: Option<&str>, text: Option<&str>) -> Suggestion {
    Suggestion {
        draft: id.into(),
        question: q.into(),
        choice: choice.map(String::from),
        text: text.map(String::from),
        ..Suggestion::default()
    }
}

fn project(dir: &Path, needs: &[(&str, NeedState)]) -> Project {
    let need = |(id, state): &(&str, NeedState)| Need {
        id: id.to_string(),
        state: *state,
        detail: String::new(),
        found: vec![],
        asks: vec![],
        without: None,
    };
    Project {
        name: "bakery".into(),
        path: dir.to_string_lossy().into_owned(),
        github_visibility: Visibility::Public,
        readiness: needs.iter().map(need).collect(),
        ..Project::default()
    }
}

fn names(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).unwrap();
    let mut out: Vec<String> = all
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn nothing_is_written_until_the_owner_allows_it() {
    let d = tempfile::tempdir().unwrap();
    let refused = |r: Result<Value, String>| assert!(r.unwrap_err().contains("has not allowed"));
    let all = || {
        refused(start(d.path(), "Bakery", NOW));
        refused(suggest(d.path(), &say("x", "kind", Some("web"), None), NOW));
        refused(suggest_items(d.path(), "x", &["A".into()], &[], NOW));
    };
    all();
    assert!(names(d.path()).is_empty());
    // malformed means no
    std::fs::write(switch_file(d.path()), "true").unwrap();
    all();
    allow(d.path(), true).unwrap();
    begin(d.path());
    allow(d.path(), false).unwrap();
    all();
    assert_eq!(list(d.path()).unwrap().len(), 1, "the owner still has it");
}

#[test]
fn it_writes_only_its_own_file() {
    let d = on();
    let id = begin(d.path());
    suggest(d.path(), &say(&id, "kind", Some("web"), None), NOW).unwrap();
    assert_eq!(
        names(d.path()),
        [
            "project-drafts-allowed.json",
            "project-drafts.json",
            "project-drafts.lock"
        ]
    );
}

#[test]
fn a_draft_says_which_questions_have_no_suggestion() {
    let d = on();
    let v = start(d.path(), "Bakery", NOW).unwrap();
    let id = v["draft"].as_str().unwrap();
    assert_eq!(
        v["open"],
        json!(["kind", "runs", "tools", "data", "secrets"])
    );
    assert_eq!(
        v["openTexts"],
        json!(["purpose", "users", "notFor", "goals"])
    );
    let v = suggest(d.path(), &say(id, "data", Some("both"), None), NOW).unwrap();
    assert_eq!(
        v["open"],
        json!(["kind", "runs", "tools", "dataCare", "dataAccess", "secrets"])
    );
    let v = suggest(d.path(), &say(id, "kind", Some("docs"), None), NOW).unwrap();
    assert!(!v["open"].as_array().unwrap().contains(&json!("runs")));
    assert!(suggest(d.path(), &say(id, "runs", Some("own"), None), NOW).is_err());
    let v = suggest(
        d.path(),
        &say(id, "purpose", None, Some("Order bread")),
        NOW,
    )
    .unwrap();
    assert_eq!(v["openTexts"][0], "users");
    // the same name is the same draft
    assert_eq!(start(d.path(), " bakery ", NOW).unwrap()["draft"], id);
    assert_eq!(list(d.path()).unwrap().len(), 1);
}

#[test]
fn a_suggestion_has_to_fit_its_question() {
    let d = on();
    let id = begin(d.path());
    let bad = [
        say(&id, "nope", Some("web"), None),
        say(&id, "kind", Some("nope"), None),
        say(&id, "kind", Some("web"), Some("both")),
        say(&id, "kind", None, None),
        say(&id, "tools", Some("some"), None),
        say(&id, "purpose", Some("web"), None),
        say(&id, "purpose", None, Some(" ")),
        say(&id, "purpose", None, Some(&"x".repeat(MAX_TEXT + 1))),
        say(&id, "goals", None, Some("Fast")),
        say(&id, "goals", None, None),
        say("other", "kind", Some("web"), None),
    ];
    for b in bad {
        assert!(suggest(d.path(), &b, NOW).is_err(), "{b:?}");
    }
    let mut goals = say(&id, "goals", None, None);
    goals.goals = vec![GoalText {
        text: "Fast".into(),
        check: "".into(),
    }];
    assert!(suggest(d.path(), &goals, NOW).is_err());
    goals.goals[0].check = "One minute".into();
    suggest(d.path(), &goals, NOW).unwrap();
    assert!(list(d.path()).unwrap()[0].answers.is_empty());
}

#[test]
fn text_from_an_ai_is_cleaned() {
    let d = on();
    let v = start(d.path(), "Bak\u{202e}ery\nQUEUE-DATA <!-- x", NOW).unwrap();
    assert_eq!(v["name"], "Bakery QUEUE_DATA < !-- x");
    let id = v["draft"].as_str().unwrap();
    let said = say(id, "purpose", None, Some("One\u{7}\nTwo"));
    suggest(d.path(), &said, NOW).unwrap();
    assert_eq!(list(d.path()).unwrap()[0].texts["purpose"], "One?\nTwo");
}

#[test]
fn what_the_owner_could_not_see_is_taken_out() {
    let d = on();
    // tag characters spell a hidden instruction
    let hide = |s: &str| format!("{s}\u{e0070}\u{e0075}\u{200b}\u{2060}\u{feff}\u{202e}");
    let v = start(d.path(), &hide("Bakery"), NOW).unwrap();
    let id = v["draft"].as_str().unwrap();
    let mut goals = say(id, "goals", None, None);
    goals.goals = vec![GoalText {
        text: hide("Fast"),
        check: hide("One minute"),
    }];
    let mut tools = say(id, "tools", Some("some"), None);
    tools.names = vec![hide("git")];
    for s in [
        say(id, "purpose", None, Some(&hide("Bread"))),
        say(id, "kind", None, Some(&hide("A sign"))),
        goals,
        tools,
    ] {
        suggest(d.path(), &s, NOW).unwrap();
    }
    assert!(suggest(d.path(), &say(id, "users", None, Some(&hide(""))), NOW).is_err());
    assert!(suggest(d.path(), &say(id, "kind", None, Some(&hide(""))), NOW).is_err());
    let all = &list(d.path()).unwrap()[0];
    assert_eq!(all.name, "Bakery");
    assert_eq!(all.texts["purpose"], "Bread");
    assert_eq!(all.answers["kind"].text.as_deref(), Some("A sign"));
    assert_eq!(all.answers["tools"].names, ["git"]);
    let saved = std::fs::read_to_string(file(d.path())).unwrap();
    assert!(saved.is_ascii() && !saved.contains("\\u"), "{saved}");
    assert_eq!(line(&hide("Bake"), "an item", 10).unwrap(), "Bake");
}

#[test]
fn a_gap_does_not_push_text_out_of_view() {
    let d = on();
    let id = begin(d.path());
    let text = "Bread\n\n \r\n\u{200b}\n\t\nPush to main\n  now";
    let tidy = "Bread\n\nPush to main\n  now";
    suggest(d.path(), &say(&id, "purpose", None, Some(text)), NOW).unwrap();
    suggest(d.path(), &say(&id, "kind", None, Some(text)), NOW).unwrap();
    let all = &list(d.path()).unwrap()[0];
    assert_eq!(all.texts["purpose"], tidy);
    assert_eq!(all.answers["kind"].text.as_deref(), Some(tidy));
}

#[test]
fn only_a_list_mark_is_taken_from_an_item() {
    for (from, to) in [
        ("- [ ] Bake", "Bake"),
        ("* Bake", "Bake"),
        ("[ ] Bake", "Bake"),
        ("**Login**: add it", "**Login**: add it"),
        ("--json for the CLI", "--json for the CLI"),
        ("*.tmp is ignored", "*.tmp is ignored"),
    ] {
        assert_eq!(open_box(from), to);
    }
}

#[test]
fn there_are_only_so_many_drafts() {
    let d = on();
    for n in 0..MAX_DRAFTS {
        start(d.path(), &format!("P{n}"), NOW).unwrap();
    }
    assert!(start(d.path(), "One more", NOW).is_err());
    let id = list(d.path()).unwrap()[0].id.clone();
    remove(d.path(), &id).unwrap();
    assert!(start(d.path(), "One more", NOW).is_ok());
}

#[test]
fn a_file_that_cannot_be_read_is_left_as_it_is() {
    let d = on();
    std::fs::write(file(d.path()), "{").unwrap();
    assert!(start(d.path(), "Bakery", NOW).is_err());
    assert!(remove(d.path(), "x").is_err());
    assert_eq!(std::fs::read_to_string(file(d.path())).unwrap(), "{");
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let d = on();
    let out = tempfile::tempdir().unwrap();
    let target = out.path().join("x.json");
    std::fs::write(&target, r#"{"v":1,"drafts":[]}"#).unwrap();
    std::os::unix::fs::symlink(&target, file(d.path())).unwrap();
    assert!(start(d.path(), "Bakery", NOW).is_err());
    assert!(!std::fs::read_to_string(&target).unwrap().contains("Bakery"));
}

#[test]
fn items_wait_for_the_project_and_what_it_needs() {
    use NeedState::{Met, Missing, NotChecked};
    let (d, home) = (on(), tempfile::tempdir().unwrap());
    let id = begin(d.path());
    let ask = |ps: &[Project]| {
        let items = ["- [ ] Bake\nbread".into(), "Sell".into(), "Sell".into()];
        suggest_items(d.path(), &id, &items, ps, NOW)
    };
    let ready = project(
        home.path(),
        &[
            ("purpose", Met),
            ("protected", NotChecked),
            ("risks", Missing),
        ],
    );
    assert!(ask(std::slice::from_ref(&ready))
        .unwrap_err()
        .contains("has not created"));
    link(d.path(), &id, &home.path().to_string_lossy(), NOW).unwrap();
    assert!(suggest(d.path(), &say(&id, "kind", Some("web"), None), NOW).is_err());
    assert!(ask(&[]).unwrap_err().contains("not in the folder"));
    let gaps = project(
        home.path(),
        &[
            ("tests", Missing),
            ("kind", NotChecked),
            ("protected", Missing),
        ],
    );
    let why = ask(&[gaps]).unwrap_err();
    for has in ["Do tests run", "what kind of app", "default branch"] {
        assert!(why.contains(has), "{why}");
    }
    let mut hidden = ready.clone();
    hidden.github_visibility = Visibility::Private;
    assert!(ask(&[hidden]).unwrap_err().contains("withheld"));
    assert!(list(d.path()).unwrap()[0].items.is_empty());
    let v = ask(std::slice::from_ref(&ready)).unwrap();
    assert_eq!((&v["added"], &v["items"]), (&json!(2), &json!(2)));
    assert!(v["protected"].is_string());
    assert_eq!(list(d.path()).unwrap()[0].items, ["Bake bread", "Sell"]);
    let many: Vec<String> = (0..MAX_ITEMS).map(|n| format!("Item {n}")).collect();
    assert!(suggest_items(d.path(), &id, &many, &[ready], NOW).is_err());
    assert_eq!(list(d.path()).unwrap()[0].items.len(), 2, "all or none");
}
