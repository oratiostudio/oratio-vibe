use super::*;
use crate::readiness::{read, NeedState};
use crate::scan::{scan_project, ScanOptions};
use crate::survey::{accept, answer};

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    dir: tempfile::TempDir,
}

fn fix() -> Fix {
    let f = Fix {
        data: tempfile::tempdir().unwrap(),
        dir: tempfile::tempdir().unwrap(),
    };
    crate::git::run(f.dir.path(), &["init", "-q"]).unwrap();
    f
}

impl Fix {
    fn p(&self) -> Project {
        let path = self.dir.path().to_string_lossy();
        scan_project(&path, &ScanOptions { use_gh: false }).unwrap()
    }
    fn survey(&self, all: &[(&str, &str)]) -> Survey {
        let p = self.p();
        accept(self.data.path(), &p, NOW).unwrap();
        for (q, a) in all {
            let (choice, text) = match a.strip_prefix("own:") {
                Some(t) => (None, Some(t)),
                None => (Some(*a), None),
            };
            answer(self.data.path(), &p, q, choice, text, &[], NOW).unwrap();
        }
        crate::survey::read(self.data.path(), &p).unwrap()
    }
    fn put(&self, rel: &str, text: &str) {
        let at = self.dir.path().join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
}

const WEB: [(&str, &str); 7] = [
    ("kind", "web"),
    ("runs", "hosted"),
    ("tools", "none"),
    ("data", "both"),
    ("dataCare", "provider"),
    ("dataAccess", "self"),
    ("secrets", "manager"),
];

fn about() -> About {
    About {
        name: "Bakery".into(),
        purpose: "Order bread | the day before.\n# Not a heading\n- [ ] not an item <!-- x".into(),
        users: "People in the street".into(),
        not_for: "No delivery".into(),
        goals: vec![
            GoalText {
                text: "Order in | a minute".into(),
                check: "Five people\ndo it".into(),
            },
            GoalText {
                text: "Nothing is lost".into(),
                check: "A test order arrives".into(),
            },
        ],
    }
}

fn file<'a>(d: &'a Draft, path: &str) -> &'a FileDraft {
    d.files.iter().find(|f| f.path == path).unwrap()
}

#[test]
fn the_files_meet_what_files_and_answers_can_meet() {
    let f = fix();
    let survey = f.survey(&WEB);
    let d = draft(&f.p(), &survey, &about()).unwrap();
    assert_eq!(
        d.files.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(),
        PATHS
    );
    assert!(d.files.iter().all(|x| x.there.is_none()));
    for x in &d.files {
        f.put(&x.path, &x.text);
    }
    let p = f.p();
    assert!(matches!(p.manifest, ManifestState::Valid(_)));
    assert!(p.items.is_empty(), "{:?}", p.items);
    let needs = read(&p, None, Some(&survey));
    let state = |id: &str| needs.iter().find(|n| n.id == id).unwrap().state;
    for id in [
        "purpose",
        "success",
        "kind",
        "tools",
        "data",
        "dataCare",
        "dataAccess",
        "secrets",
        "agentRules",
        "decisions",
        "leadPrompt",
    ] {
        assert_eq!(state(id), NeedState::Met, "{id}");
    }
    // the app writes no workflow, and it names no risk for the owner
    assert_eq!(state("tests"), NeedState::Missing);
    assert_eq!(state("risks"), NeedState::Missing);
    assert_eq!(p.log.len(), 7);
    assert!(p
        .log
        .iter()
        .all(|e| e.state == decisions::LogState::Closed && e.date.is_some()));
    let goals = goals::look(Path::new(&p.path)).goals;
    assert_eq!(goals.len(), 2);
    assert_eq!(goals[0].text, "Order in / a minute");
    assert_eq!(goals[0].check.as_deref(), Some("Five people do it"));
    // everything is there now, so nothing is left to create
    let again = draft(&p, &survey, &about()).unwrap();
    assert!(again
        .files
        .iter()
        .all(|x| x.there.as_deref() == Some(x.path.as_str())));
    assert_ne!(again.digest, d.digest);
}

#[test]
fn the_owners_words_stay_text() {
    let f = fix();
    let mut all = WEB;
    all[0].1 = "own:A | box\n| D9 | x <!-- y";
    let d = draft(&f.p(), &f.survey(&all), &about()).unwrap();
    let design = &file(&d, "docs/DESIGN.md").text;
    assert!(design.contains("\n\\# Not a heading\n"));
    assert!(!d.files.iter().any(|x| x.text.contains("<!--")));
    let rows = file(&d, "DECISIONS.md")
        .text
        .lines()
        .filter(|l| l.starts_with("| D"));
    assert!(rows.clone().all(|l| l.matches('|').count() == 7));
    assert_eq!(rows.count(), 7);
}

#[test]
fn a_project_of_documents_gets_rules_that_fit() {
    let f = fix();
    let all = [
        ("kind", "docs"),
        ("tools", "none"),
        ("data", "none"),
        ("secrets", "none"),
    ];
    let d = draft(&f.p(), &f.survey(&all), &about()).unwrap();
    let rules = &file(&d, "AGENTS.md").text;
    assert!(rules.contains("nothing to build or test") && !rules.contains("Run the tests"));
    assert!(rules.contains("keeps no data about people") && rules.contains("uses no password"));
}

#[test]
fn a_file_that_does_the_same_is_kept_and_named() {
    let f = fix();
    f.put("PRD.md", "# x");
    f.put("docs/GOALS.md", "x");
    f.put("TODO.md", "- [ ] a");
    f.put("notes/WHY.md", "x");
    f.put(
        ".agentic/project.toml",
        "schema = 1\n[[trackers]]\npath = \"notes/WHY.md\"\nkind = \"decisions\"\n",
    );
    let d = draft(&f.p(), &f.survey(&WEB), &about()).unwrap();
    let there = |p: &str| file(&d, p).there.as_deref();
    assert_eq!(there("docs/DESIGN.md"), Some("PRD.md"));
    assert_eq!(there("GOALS.md"), Some("docs/GOALS.md"));
    assert_eq!(there("ROADMAP.md"), Some("TODO.md"));
    assert_eq!(there("DECISIONS.md"), Some("notes/WHY.md"));
    assert_eq!(there("RISKS.md"), None);
    let rules = &file(&d, "AGENTS.md").text;
    for name in ["`PRD.md`", "`docs/GOALS.md`", "`notes/WHY.md`", "`TODO.md`"] {
        assert!(rules.contains(name), "{name}");
    }
}

#[test]
fn it_waits_for_every_answer_and_text() {
    let f = fix();
    let p = f.p();
    assert!(draft(&p, &Survey::default(), &about())
        .unwrap_err()
        .contains("notice"));
    let some = f.survey(&WEB[..6]);
    assert!(draft(&p, &some, &about())
        .unwrap_err()
        .contains("1 question still has"));
    let all = f.survey(&WEB[6..]);
    assert!(draft(&p, &all, &about()).is_ok());
    let wrong: [fn(&mut About); 7] = [
        |a| a.name = " ".into(),
        |a| a.purpose = "TBD".into(),
        |a| a.not_for = "x".repeat(MAX_TEXT + 1),
        |a| a.goals.clear(),
        |a| a.goals[1].check = "-".into(),
        |a| a.goals = vec![a.goals[0].clone(); MAX_GOALS + 1],
        |a| a.users = "\n\t".into(),
    ];
    for (n, change) in wrong.into_iter().enumerate() {
        let mut a = about();
        change(&mut a);
        assert!(draft(&p, &all, &a).is_err(), "{n}");
    }
}

#[test]
fn created_files_are_noted_and_only_the_known_ones() {
    let f = fix();
    let p = f.p();
    note(f.data.path(), &p, &[], NOW).unwrap();
    assert!(note(f.data.path(), &p, &["src/main.rs".into()], NOW).is_err());
    note(
        f.data.path(),
        &p,
        &["GOALS.md".into(), "AGENTS.md".into()],
        NOW,
    )
    .unwrap();
    let log = record::log_of(f.data.path(), &p).unwrap();
    assert_eq!(
        (log.events.len(), log.unknown, log.damaged.len()),
        (1, 0, 0)
    );
    let said = lines(&log, &|_| true);
    assert_eq!(said[0].1, "owner created GOALS.md, AGENTS.md");
    assert!(!valid(&json!({ "by": "owner", "created": ["../x"] })));
}

#[test]
fn a_spec_or_a_checklist_is_no_roadmap() {
    let f = fix();
    f.put("docs/specs/login.md", "- [ ] a");
    f.put("docs/plans/ROADMAP.md", "- [ ] a");
    f.put("RELEASE_CHECKLIST.md", "- [ ] a");
    f.put("IN_FLIGHT.md", "- a");
    let d = draft(&f.p(), &f.survey(&WEB), &about()).unwrap();
    assert_eq!(file(&d, "ROADMAP.md").there, None);
    f.put("docs/BUILD_PLAN.md", "- [ ] a");
    let d = draft(&f.p(), &f.survey(&[]), &about()).unwrap();
    assert_eq!(
        file(&d, "ROADMAP.md").there.as_deref(),
        Some("docs/BUILD_PLAN.md")
    );
}

#[test]
fn a_file_is_named_as_the_disk_has_it() {
    let f = fix();
    f.put("roadmap.md", "- [ ] R1 one");
    let survey = f.survey(&WEB);
    let d = draft(&f.p(), &survey, &about()).unwrap();
    assert_eq!(file(&d, "ROADMAP.md").there.as_deref(), Some("roadmap.md"));
    for x in d.files.iter().filter(|x| x.there.is_none()) {
        f.put(&x.path, &x.text);
    }
    assert_eq!(f.p().items.len(), 1);
}

#[test]
fn the_rules_say_that_env_is_ignored_only_when_it_is() {
    let env = |ignore: Option<&str>| {
        let f = fix();
        if let Some(t) = ignore {
            f.put(".gitignore", t);
        }
        let mut all = WEB;
        all[6].1 = "env";
        let d = draft(&f.p(), &f.survey(&all), &about()).unwrap();
        let says = file(&d, "AGENTS.md").text.contains("which Git ignores");
        assert_eq!(says, !d.env_open);
        says
    };
    // one that Git already keeps is not ignored
    let f = fix();
    f.put(".env", "A=1");
    f.put(".gitignore", ".env\n");
    crate::git::run(f.dir.path(), &["add", "-f", ".env"]).unwrap();
    let mut all = WEB;
    all[6].1 = "env";
    assert!(draft(&f.p(), &f.survey(&all), &about()).unwrap().env_open);
    assert!(env(None) && env(Some(".env*\n")));
    assert!(!env(Some("node_modules/\n")));
}

#[test]
fn own_words_about_data_are_not_read_as_a_yes() {
    let f = fix();
    let mut all = WEB;
    all[3].1 = "own:Nothing at all";
    let d = draft(&f.p(), &f.survey(&all), &about()).unwrap();
    let rules = &file(&d, "AGENTS.md").text;
    assert!(rules.contains("Read in `DECISIONS.md` what data about people"));
    assert!(!rules.contains("keeps data about people") && !rules.contains("keeps no data"));
}

#[test]
fn a_task_list_is_a_list_of_work() {
    for (name, is) in [
        ("TASK_LIST.md", true),
        ("docs/task-list.md", true),
        ("TODO.md", true),
        ("STATE.md", false),
        ("list-of-one-task.md", false),
    ] {
        assert_eq!(is_roadmap(name), is, "{name}");
    }
}

#[test]
fn the_rules_name_a_folder_as_the_disk_has_it() {
    let f = fix();
    f.put("Docs/notes.md", "x");
    let own = exists(f.dir.path(), "docs");
    let d = draft(&f.p(), &f.survey(&WEB), &about()).unwrap();
    // only where a disk takes both for the same folder
    let name = if own {
        "`Docs/DESIGN.md`"
    } else {
        "`docs/DESIGN.md`"
    };
    assert!(file(&d, "AGENTS.md").text.contains(name));
}
