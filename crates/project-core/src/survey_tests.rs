use super::*;
use crate::readiness::{Need, NeedState};

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    p: Project,
    _dir: tempfile::TempDir,
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let p = Project {
        path: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    Fix {
        data: tempfile::tempdir().unwrap(),
        p,
        _dir: dir,
    }
}

impl Fix {
    fn say(&self, q: &str, choice: Option<&str>, text: Option<&str>) -> Result<Survey, String> {
        answer(self.data.path(), &self.p, q, choice, text, &[], NOW)
    }
    fn pick(&self, q: &str, choice: &str) -> Survey {
        self.say(q, Some(choice), None).unwrap()
    }
    fn name(&self, names: &[&str]) -> Result<Survey, String> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let yes = Some("some");
        answer(self.data.path(), &self.p, "tools", yes, None, &names, NOW)
    }
    fn aside(&self, need: &str, on: bool, why: &str) -> Result<Survey, String> {
        set_aside(self.data.path(), &self.p, need, on, why, NOW)
    }
    fn origin(&self, url: &str) {
        for args in [vec!["init", "-q"], vec!["config", "remote.origin.url", url]] {
            let git = std::process::Command::new("git")
                .args(["-C", &self.p.path])
                .args(args)
                .status();
            assert!(git.unwrap().success());
        }
    }
    fn accept(&self) -> Survey {
        accept(self.data.path(), &self.p, NOW).unwrap()
    }
    fn file(&self) -> String {
        std::fs::read_to_string(record::record_file(self.data.path(), &self.p)).unwrap_or_default()
    }
    fn need(&self, id: &str) -> Need {
        let s = read(self.data.path(), &self.p).unwrap();
        let all = readiness::read(&self.p, None, Some(&s));
        all.into_iter().find(|n| n.id == id).unwrap()
    }
}

#[test]
fn every_question_is_about_a_required_need_and_has_two_to_five_choices() {
    let mut ids = std::collections::HashSet::new();
    let raw: Value = serde_json::from_str(include_str!("survey.json")).unwrap();
    for (q, raw) in questions().iter().zip(raw["questions"].as_array().unwrap()) {
        assert!(ids.insert(&q.id));
        assert!(readiness::ask_of(&q.need).is_some(), "{}", q.need);
        assert!(!readiness::can_set_aside(&q.need));
        assert!((2..=5).contains(&q.choices.len()));
        if let Some(w) = &q.when {
            assert!(ids.contains(&w.question) && fits(&w.question, Some(&w.not)));
        }
        // a recommended choice comes first, and there is one at most
        for (n, c) in raw["choices"].as_array().unwrap().iter().enumerate() {
            assert!(c["recommended"] != true || n == 0);
            assert!(!c["means"].as_str().unwrap().is_empty());
        }
    }
}

#[test]
fn nothing_is_answered_before_the_notice_is_accepted() {
    let f = fix();
    assert!(f.say("kind", Some("web"), None).is_err());
    assert_eq!(f.file(), "");
    assert!(f.accept().accepted.is_some());
    let once = f.file();
    f.accept();
    assert_eq!(f.file(), once);
    assert_eq!(f.pick("kind", "web").answers.len(), 1);
}

#[test]
fn a_later_answer_counts_and_the_earlier_one_stays() {
    let f = fix();
    f.accept();
    f.pick("kind", "web");
    let before = f.file();
    f.pick("kind", "web");
    assert_eq!(f.file(), before);
    let s = f.say("kind", None, Some(" A \u{202e}watch app\n")).unwrap();
    assert_eq!(s.answers["kind"].text.as_deref(), Some("A ?watch app"));
    assert_eq!(s, read(f.data.path(), &f.p).unwrap());
    assert!(f.file().starts_with(&before));
    assert_eq!(f.file().lines().count(), 3);
}

#[test]
fn an_answer_has_to_fit_its_question() {
    let f = fix();
    f.accept();
    let long = "x".repeat(MAX_TEXT + 1);
    for (q, choice, text) in [
        ("nothing", Some("web"), None),
        ("kind", Some("none"), None),
        ("kind", None, None),
        ("kind", Some("web"), Some("too")),
        ("kind", None, Some(" \n")),
        ("kind", None, Some(long.as_str())),
        // asked only when it keeps such data
        ("dataCare", Some("provider"), None),
    ] {
        assert!(f.say(q, choice, text).is_err(), "{q} {choice:?}");
    }
    f.pick("data", "none");
    assert!(f.say("dataCare", Some("provider"), None).is_err());
    f.p_remote();
}

impl Fix {
    fn p_remote(&self) {
        let p = Project {
            remote_only: true,
            ..self.p.clone()
        };
        assert!(accept(self.data.path(), &p, NOW).is_err());
    }
}

#[test]
fn answers_meet_what_no_file_can() {
    let f = fix();
    f.accept();
    assert_eq!(f.need("kind").state, NeedState::NotChecked);
    f.pick("kind", "web");
    let n = f.need("kind");
    assert_eq!(
        (n.state, n.detail.as_str()),
        (NeedState::NotChecked, "1 of 2 questions answered")
    );
    f.pick("runs", "hosted");
    let n = f.need("kind");
    assert_eq!(n.state, NeedState::Met);
    assert_eq!(n.found, ["Website or web app", "With a hosting service"]);

    f.name(&["surely-not-a-program-zzz"]).unwrap();
    assert_ne!(f.need("tools").state, NeedState::Met);
    f.pick("tools", "none");
    assert_eq!(f.need("tools").state, NeedState::Met);
    // where secrets are kept is only half of it: Git has to leave them out too
    f.pick("secrets", "env");
    assert_ne!(f.need("secrets").state, NeedState::Met);
}

#[test]
fn personal_data_adds_two_needs_and_an_own_answer_is_taken_as_such_data() {
    let f = fix();
    f.accept();
    let has = |id: &str| {
        let s = read(f.data.path(), &f.p).unwrap();
        readiness::read(&f.p, None, Some(&s))
            .iter()
            .any(|n| n.id == id)
    };
    assert!(!has("dataCare"));
    f.pick("data", "none");
    assert!(!has("dataCare"));
    f.say("data", None, Some("Photos of guests")).unwrap();
    assert!(has("dataCare") && has("dataAccess"));
    f.pick("dataCare", "provider");
    assert_eq!(f.need("dataCare").state, NeedState::Met);
    assert_eq!(f.need("dataAccess").state, NeedState::NotChecked);
}

#[test]
fn only_a_recommended_need_can_be_set_aside_and_only_with_a_reason() {
    let f = fix();
    for need in ["tests", "nothing"] {
        assert!(f.aside(need, true, "later").is_err());
    }
    assert!(f.aside("risks", true, " ").is_err());
    f.aside("risks", true, "A toy").unwrap();
    let n = f.need("risks");
    assert_eq!(
        (n.state, n.found),
        (NeedState::SetAside, vec!["A toy".to_string()])
    );
    f.aside("risks", false, "").unwrap();
    assert_eq!(f.need("risks").state, NeedState::Missing);
    // what is there counts as there
    f.aside("risks", true, "A toy").unwrap();
    std::fs::write(Path::new(&f.p.path).join("LICENSE"), "MIT").unwrap();
    f.aside("licence", true, "Not now").unwrap();
    let p = Project {
        github_visibility: crate::manifest::Visibility::Public,
        ..f.p.clone()
    };
    let s = read(f.data.path(), &p).unwrap();
    let all = readiness::read(&p, None, Some(&s));
    let licence = all.iter().find(|n| n.id == "licence").unwrap();
    assert_eq!(licence.state, NeedState::Met);
}

#[test]
fn the_wait_of_new_items_can_be_set_aside_only_with_work_under_way() {
    let f = fix();
    assert!(f
        .aside(HOLD, true, "Small fixes")
        .unwrap_err()
        .contains("no work items"));
    std::fs::create_dir(Path::new(&f.p.path).join(".git")).unwrap();
    std::fs::write(Path::new(&f.p.path).join("ROADMAP.md"), "- [ ] One thing\n").unwrap();
    assert!(f.aside(HOLD, true, " ").is_err());
    f.aside(HOLD, true, "Small fixes").unwrap();
    let kept = || read(f.data.path(), &f.p).unwrap().aside;
    assert_eq!(kept()[HOLD].why, "Small fixes");
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    let said = |hide| format!("{:?}", lines(&log, &|_| true, hide, None));
    assert!(said(false).contains("New items wait") && said(false).contains("Small fixes"));
    assert!(!said(true).contains("Small fixes"));
    f.aside(HOLD, false, "").unwrap();
    assert!(!kept().contains_key(HOLD));
}

#[test]
fn a_line_that_a_person_wrote_into_the_record_sets_no_required_need_aside() {
    let f = fix();
    f.accept();
    let path = record::record_file(f.data.path(), &f.p);
    let line = r#"{"v":1,"seq":9,"at":"2026-12-24T00:00:00Z","kind":"survey","data":{"what":"aside","need":"tests","on":true,"why":"x","by":"owner"}}"#;
    std::fs::write(
        &path,
        format!("{}{line}\nnot json \"kind\":\"survey\"\n", f.file()),
    )
    .unwrap();
    assert!(read(f.data.path(), &f.p).unwrap().aside.is_empty());
}

#[test]
fn saved_answers_that_cannot_be_read_meet_nothing() {
    let f = fix();
    for id in ["kind", "tools", "data"] {
        let all = readiness::read(&f.p, None, None);
        let n = all.iter().find(|n| n.id == id).unwrap();
        assert_eq!(n.state, NeedState::NotChecked);
        assert!(n.detail.contains("could not be read"), "{id}");
    }
}

#[test]
fn the_audit_lines_leave_private_words_out() {
    let f = fix();
    f.accept();
    f.say("kind", None, Some("Secret thing")).unwrap();
    f.aside("risks", true, "Secret reason").unwrap();
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    assert_eq!((log.unknown, log.damaged.len()), (0, 0));
    let words = |redact| format!("{:?}", lines(&log, &|_| true, redact, None));
    assert!(words(false).contains("Secret thing") && words(false).contains("Secret reason"));
    assert!(!words(true).contains("Secret"));
    assert!(words(false).contains("What kind of app is it?"));
    // the question alone can tell the answer to another one
    assert!(!words(true).contains("What kind") && !words(true).contains("risks"));
    assert_eq!(words(true).matches("owner").count(), 3);
    assert!(lines(&log, &|_| false, false, None).is_empty());
}

#[test]
fn own_words_about_tools_and_secrets_are_not_judged() {
    let f = fix();
    f.accept();
    f.say("tools", None, Some("No, just crates")).unwrap();
    let n = f.need("tools");
    assert_eq!(
        (n.state, n.without.is_some()),
        (NeedState::NotChecked, true)
    );
    let git = std::process::Command::new("git")
        .args(["init", "-q", &f.p.path])
        .status();
    assert!(git.unwrap().success());
    std::fs::write(Path::new(&f.p.path).join(".gitignore"), ".env*\n").unwrap();
    let state = || {
        let p = Project {
            git: true,
            ..f.p.clone()
        };
        let s = read(f.data.path(), &p).unwrap();
        let all = readiness::read(&p, None, Some(&s));
        all.iter().find(|n| n.id == "secrets").unwrap().state
    };
    f.say("secrets", None, Some("In config.js")).unwrap();
    assert_eq!(state(), NeedState::NotChecked);
    f.pick("secrets", "manager");
    assert_eq!(state(), NeedState::Met);
}

#[test]
fn a_repository_that_is_not_shared_tells_nothing_of_the_answers() {
    let list = |say: &dyn Fn(&Fix)| {
        let f = fix();
        f.accept();
        say(&f);
        let s = read(f.data.path(), &f.p).unwrap();
        let p = Project {
            readiness: readiness::read(&f.p, None, Some(&s)),
            ..f.p.clone()
        };
        let out = crate::share::for_output(&p).readiness;
        serde_json::to_string(&out).unwrap()
    };
    let one = list(&|f| {
        f.pick("data", "none");
        f.pick("tools", "none");
        f.pick("kind", "web");
    });
    let other = list(&|f| {
        f.pick("data", "both");
        f.pick("dataCare", "provider");
        f.name(&["secret-tool"]).unwrap();
        f.say("kind", None, Some("Secret")).unwrap();
    });
    assert_eq!(one, other);
    // nor that anything was answered or set aside
    assert_eq!(one, list(&|_| ()));
    assert_eq!(one, list(&|f| drop(f.aside("risks", true, "Secret"))));
}

#[test]
fn answers_stay_with_their_repository() {
    let f = fix();
    f.accept();
    f.pick("kind", "web");
    let words = |f: &Fix| {
        let log = record::log_of(f.data.path(), &f.p).unwrap();
        let now = slug_of(&f.p);
        format!("{:?}", lines(&log, &|_| true, false, now.as_deref()))
    };
    // answered before it was on GitHub
    f.origin("https://github.com/o/app");
    assert!(slug_of(&f.p).is_some());
    assert_eq!(read(f.data.path(), &f.p).unwrap().answers.len(), 1);
    f.say("runs", None, Some("Secret place")).unwrap();
    f.origin("https://github.com/O/App");
    assert_eq!(read(f.data.path(), &f.p).unwrap().answers.len(), 2);
    assert!(words(&f).contains("Secret place"));
    // the folder holds another repository now
    f.origin("https://github.com/o/other");
    let s = read(f.data.path(), &f.p).unwrap();
    assert!(!s.answers.contains_key("runs"));
    assert!(!words(&f).contains("Secret") && words(&f).contains("another repository"));
    // also one that is not on GitHub
    f.origin("https://gitlab.com/o/app.git");
    let s = read(f.data.path(), &f.p).unwrap();
    assert!(!s.answers.contains_key("runs") && !words(&f).contains("Secret"));
}

#[test]
fn programs_are_named_and_looked_for() {
    let f = fix();
    f.accept();
    assert!(f.say("tools", Some("some"), None).is_err());
    for bad in ["../x", "a/b", "C:x", " ", ".hidden", "~x"] {
        assert!(f.name(&[bad]).is_err(), "{bad}");
    }
    let many: Vec<String> = (0..=MAX_NAMES).map(|n| format!("p{n}")).collect();
    assert!(f
        .name(&many.iter().map(String::as_str).collect::<Vec<_>>())
        .is_err());
    // names go with "yes" only
    let git = ["git".to_string()];
    for (choice, text) in [(Some("none"), None), (None, Some("x"))] {
        let said = answer(f.data.path(), &f.p, "tools", choice, text, &git, NOW);
        assert!(said.is_err());
    }
    let s = f.name(&[" git ", "GIT"]).unwrap();
    assert_eq!(s.answers["tools"].names, ["git"]);
    let n = f.need("tools");
    assert_eq!(
        (n.state, n.found),
        (NeedState::Met, vec!["git".to_string()])
    );
    assert!(n.without.is_some() && n.asks.is_empty());
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    assert!(format!("{:?}", lines(&log, &|_| true, false, None)).contains("Yes: git"));
}

#[test]
fn a_yes_from_before_names_were_asked_is_asked_again() {
    let f = fix();
    f.accept();
    let line = r#"{"v":1,"seq":9,"at":"2026-12-24T00:00:00Z","kind":"survey","data":{"what":"answer","question":"tools","choice":"some","text":null,"by":"owner","repo":null}}"#;
    let path = record::record_file(f.data.path(), &f.p);
    std::fs::write(&path, format!("{}{line}\n", f.file())).unwrap();
    let n = f.need("tools");
    assert_eq!(
        (n.state, n.asks),
        (NeedState::Missing, vec!["tools".to_string()])
    );
    assert!(n.detail.contains("not which ones"));
    assert_eq!(f.name(&["git"]).unwrap().answers.len(), 1);
    // names written into the file by hand are checked as well
    let mut line: Value = serde_json::from_str(line).unwrap();
    line["data"]["names"] = json!(["/etc/hosts", "\\\\host\\x", "gh"]);
    std::fs::write(&path, format!("{}{line}\n", f.file())).unwrap();
    let s = read(f.data.path(), &f.p).unwrap();
    assert_eq!(s.answers["tools"].names, ["gh"]);
}

#[test]
fn documents_need_no_tests_unless_they_are_there() {
    let f = fix();
    f.accept();
    f.pick("runs", "own");
    f.pick("kind", "docs");
    let n = f.need("kind");
    // where it runs was answered before and counts no more
    assert_eq!((n.state, n.found.len()), (NeedState::Met, 1));
    assert!(f.say("runs", Some("own"), None).is_err());
    let n = f.need("tests");
    assert_eq!(n.state, NeedState::SetAside);
    assert_eq!(n.without.unwrap().state, NeedState::Missing);
    let dir = Path::new(&f.p.path).join(".github/workflows");
    std::fs::create_dir_all(&dir).unwrap();
    let ci = "on: pull_request\njobs:\n  t:\n    steps:\n      - run: npm test\n";
    std::fs::write(dir.join("ci.yml"), ci).unwrap();
    assert_eq!(f.need("tests").state, NeedState::Met);
    std::fs::remove_file(dir.join("ci.yml")).unwrap();
    f.pick("kind", "web");
    assert_eq!(f.need("tests").state, NeedState::Missing);
}

#[test]
fn an_optional_program_never_holds_a_project_back() {
    let f = fix();
    f.accept();
    let s = f
        .name(&["zzz-none optional", "ZZZ-none (Optional)"])
        .unwrap();
    assert_eq!(s.answers["tools"].names, ["zzz-none optional"]);
    let n = f.need("tools");
    assert_eq!(
        (n.state, n.found),
        (
            NeedState::Met,
            vec!["zzz-none (optional, not found)".to_string()]
        )
    );
    f.name(&["git", "zzz-none optional"]).unwrap();
    let n = f.need("tools");
    assert_eq!((n.state, n.found.len()), (NeedState::Met, 2));
    f.name(&["zzz-none", "git optional"]).unwrap();
    assert_eq!(f.need("tools").state, NeedState::NotChecked);
}

#[test]
fn a_program_the_project_lists_can_be_marked_optional() {
    let f = fix();
    let dir = Path::new(&f.p.path).join(".agentic");
    std::fs::create_dir_all(&dir).unwrap();
    let list = "schema = 1\n[[tools]]\nname = \"zzz-none\"\nkind = \"mcp\"\n";
    std::fs::write(dir.join("project.toml"), list).unwrap();
    let server = r#"{"mcpServers":{"zzz-none":{"command":"no-such-program-here"}}}"#;
    std::fs::write(Path::new(&f.p.path).join(".mcp.json"), server).unwrap();
    f.accept();
    assert_eq!(f.need("tools").state, NeedState::Missing);
    f.name(&["ZZZ-none optional"]).unwrap();
    let n = f.need("tools");
    assert_eq!(
        (n.state, n.found),
        (
            NeedState::Met,
            vec!["zzz-none (optional, not found)".to_string()]
        )
    );
}

#[test]
fn the_record_says_what_an_ai_had_suggested() {
    let f = fix();
    f.accept();
    let own = f.pick("kind", "web");
    assert!(!own.answers["kind"].suggested && !f.file().contains("suggested"));
    let some = Some("own");
    let s = confirm(f.data.path(), &f.p, "runs", some, None, &[], true, NOW).unwrap();
    assert!(s.answers["runs"].suggested);
    let path = record::record_file(f.data.path(), &f.p);
    let log = record::add_line(&path, NOW, |_| Ok(None)).unwrap();
    let words = lines(&log, &|_| true, false, None);
    assert!(
        words[2].1.contains("(suggested by an AI tool): "),
        "{words:?}"
    );
    assert!(!words[1].1.contains("suggested"));
    // changed by the owner later: no longer the AI's
    assert!(!f.pick("runs", "hosted").answers["runs"].suggested);
}

#[test]
fn open_questions_are_counted_for_a_checked_out_repository_only() {
    let mut f = fix();
    let s = read(f.data.path(), &f.p).unwrap();
    assert_eq!(open_count(&f.p, Some(&s)), 0, "not a repository");
    f.p.git = true;
    f.accept();
    let all = open_count(&f.p, Some(&s));
    assert_eq!(all as usize, s.unanswered());
    assert!(all > 0);
    let one = f.pick("kind", "web");
    assert_eq!(open_count(&f.p, Some(&one)), all - 1);
    // a record that could not be read flags nothing
    assert_eq!(open_count(&f.p, None), 0);
}

#[test]
fn a_scan_of_a_checkout_counts_its_open_questions() {
    let dir = tempfile::tempdir().unwrap();
    let git = std::process::Command::new("git")
        .args(["-C", &dir.path().to_string_lossy(), "init", "-q"])
        .status();
    assert!(git.unwrap().success());
    let options = crate::scan::ScanOptions { use_gh: false };
    let p = crate::scan::scan_project(&dir.path().to_string_lossy(), &options).unwrap();
    assert!(p.unanswered > 0);
}

#[test]
fn a_sentence_is_not_taken_as_a_programs_name() {
    let sent = |name: &str| checked("tools", Some("some"), None, &[name.into()]);
    let refused = sent("check the repo as it has the dependencies it needs");
    assert!(refused.unwrap_err().contains("reads as a sentence"));
    for name in [
        "gh",
        "SQL Server Management Studio",
        "Android Studio (optional)",
    ] {
        assert!(sent(name).is_ok(), "{name}");
    }
}
