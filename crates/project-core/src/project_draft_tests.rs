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
    let d = draft(&f.p(), &survey, &about(), None).unwrap();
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
    let again = draft(&p, &survey, &about(), None).unwrap();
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
    let d = draft(&f.p(), &f.survey(&all), &about(), None).unwrap();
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
    let d = draft(&f.p(), &f.survey(&all), &about(), None).unwrap();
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
    let d = draft(&f.p(), &f.survey(&WEB), &about(), None).unwrap();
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
    assert!(draft(&p, &Survey::default(), &about(), None)
        .unwrap_err()
        .contains("notice"));
    let some = f.survey(&WEB[..6]);
    assert!(draft(&p, &some, &about(), None)
        .unwrap_err()
        .contains("1 question still has"));
    let all = f.survey(&WEB[6..]);
    assert!(draft(&p, &all, &about(), None).is_ok());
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
        assert!(draft(&p, &all, &a, None).is_err(), "{n}");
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
    let d = draft(&f.p(), &f.survey(&WEB), &about(), None).unwrap();
    assert_eq!(file(&d, "ROADMAP.md").there, None);
    f.put("docs/BUILD_PLAN.md", "- [ ] a");
    let d = draft(&f.p(), &f.survey(&[]), &about(), None).unwrap();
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
    let d = draft(&f.p(), &survey, &about(), None).unwrap();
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
        let d = draft(&f.p(), &f.survey(&all), &about(), None).unwrap();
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
    assert!(
        draft(&f.p(), &f.survey(&all), &about(), None)
            .unwrap()
            .env_open
    );
    assert!(env(None) && env(Some(".env*\n")));
    assert!(!env(Some("node_modules/\n")));
}

#[test]
fn own_words_about_data_are_not_read_as_a_yes() {
    let f = fix();
    let mut all = WEB;
    all[3].1 = "own:Nothing at all";
    let d = draft(&f.p(), &f.survey(&all), &about(), None).unwrap();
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
    let d = draft(&f.p(), &f.survey(&WEB), &about(), None).unwrap();
    // only where a disk takes both for the same folder
    let name = if own {
        "`Docs/DESIGN.md`"
    } else {
        "`docs/DESIGN.md`"
    };
    assert!(file(&d, "AGENTS.md").text.contains(name));
}

fn only(all: &[&str]) -> Vec<String> {
    all.iter().map(|f| f.to_string()).collect()
}

#[test]
fn a_project_under_way_is_offered_only_what_it_lacks() {
    let f = fix();
    let all = lacking(&f.p());
    assert_eq!(all.len(), PATHS.len() - 1);
    assert!(!all.contains(&MANIFEST_PATH.to_string()));
    f.put("PRD.md", "# x");
    f.put("BACKLOG.md", "- [ ] A1 Bake\n");
    f.put(".gitignore", "x");
    let rest = [
        "GOALS.md",
        "RISKS.md",
        "DECISIONS.md",
        "AGENTS.md",
        STARTER_LEAD_PATH,
    ];
    assert_eq!(lacking(&f.p()), rest);
    let mut far = f.p();
    far.remote_only = true;
    assert!(lacking(&far).is_empty());
}

#[test]
fn only_the_texts_and_answers_a_picked_file_needs_are_asked_for() {
    let f = fix();
    let (p, none) = (f.p(), Survey::default());
    let named = About {
        name: "Bakery".into(),
        ..About::default()
    };
    let make = |files: &[&str], a: &About| draft(&p, &none, a, Some(&only(files)));
    let d = make(&["RISKS.md", ".gitignore"], &named).unwrap();
    let paths: Vec<_> = d.files.iter().map(|x| x.path.as_str()).collect();
    assert_eq!(paths, ["RISKS.md", ".gitignore"]);
    assert!(make(&["GOALS.md"], &named).unwrap_err().contains("goal"));
    assert!(make(&["GOALS.md"], &about()).is_ok());
    for f in FROM_ANSWERS {
        assert!(make(&[f], &about()).is_err(), "{f}");
    }
    assert!(make(&["RISKS.md"], &About::default()).is_err());
    for bad in [&[][..], &["src/main.rs"], &["RISKS.md", MANIFEST_PATH]] {
        assert!(make(bad, &about()).is_err(), "{bad:?}");
    }
}

#[test]
fn rules_for_a_project_under_way_name_only_files_that_are_there() {
    let f = fix();
    f.put("CLAUDE.md", "Use tabs.");
    f.put("BACKLOG.md", "- [ ] A1 Bake\n");
    let rules = |files: &[&str], survey: &Survey| {
        let d = draft(&f.p(), survey, &about(), Some(&only(files))).unwrap();
        file(&d, "AGENTS.md").text.clone()
    };
    let web = f.survey(&WEB);
    let alone = rules(&["AGENTS.md"], &web);
    for gone in [
        "DESIGN.md",
        "GOALS.md",
        "`DECISIONS.md`",
        "with the first code",
    ] {
        assert!(!alone.contains(gone), "{gone}");
    }
    for has in [
        "`CLAUDE.md` as well",
        "`BACKLOG.md`",
        "Find the commands",
        "Ask the owner how it is protected",
    ] {
        assert!(alone.contains(has), "{has}");
    }
    let two = rules(&["AGENTS.md", "GOALS.md", "DECISIONS.md"], &web);
    assert!(two.contains("Read `GOALS.md` and `DECISIONS.md`."));
    assert!(two.contains("Follow what `DECISIONS.md` says"));
}

#[test]
fn env_is_open_when_no_ignore_file_is_made() {
    let f = fix();
    let mut all = WEB;
    all[6].1 = "env";
    let s = f.survey(&all);
    let open = |files: &[&str]| {
        let d = draft(&f.p(), &s, &about(), Some(&only(files))).unwrap();
        d.env_open
    };
    assert!(open(&["AGENTS.md"]));
    assert!(!open(&["AGENTS.md", ".gitignore"]));
}

#[test]
fn each_file_named_for_a_need_is_one_the_app_drafts() {
    let all: Value = serde_json::from_str(include_str!("readiness.json")).unwrap();
    let files: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|q| q["file"].as_str())
        .collect();
    assert_eq!(files.len(), 7);
    assert!(files.iter().all(|f| PATHS.contains(f)));
}

#[test]
fn a_roadmap_is_offered_where_no_work_was_found() {
    let f = fix();
    let offered = || lacking(&f.p()).contains(&"ROADMAP.md".to_string());
    // none of these is a list of the project's work
    f.put(
        "GOALS.md",
        "| ID | Goal | Check |\n|---|---|---|\n| G1 | Fast | One minute |\n",
    );
    f.put(
        "DECISIONS.md",
        "| ID | Date | Decision |\n|---|---|---|\n| D1 | 2026-12-01 | SQLite |\n",
    );
    f.put("docs/test-plan.md", "Click everything.\n");
    assert!(offered());
    let d = draft(
        &f.p(),
        &f.survey(&WEB),
        &about(),
        Some(&only(&["AGENTS.md"])),
    )
    .unwrap();
    let text = &file(&d, "AGENTS.md").text;
    assert!(!text.contains("test-plan") && text.contains("Do only what a work item asks for."));
    f.put("src/part/todo.md", "- [ ] A1 Bake\n");
    assert!(!offered(), "there is work already");
    for (at, main) in [
        ("ROADMAP.md", true),
        ("docs/product-roadmap.md", true),
        ("TASK_LIST.md", true),
        ("docs/test-plan.md", false),
        ("src/part/todo.md", false),
        ("api/TODO.md", false),
    ] {
        assert_eq!(is_main_roadmap(at), main, "{at}");
    }
}

#[test]
fn rules_point_to_the_answers_only_where_they_are_written() {
    let f = fix();
    f.put("DECISIONS.md", "We use SQLite.");
    let s = f.survey(&WEB);
    let rules = |files: Option<&[String]>| {
        let d = draft(&f.p(), &s, &about(), files).unwrap();
        file(&d, "AGENTS.md").text.clone()
    };
    assert!(rules(Some(&only(&["AGENTS.md"]))).contains("Ask the owner how it is protected"));
    let both = only(&["AGENTS.md", "docs/DESIGN.md"]);
    for text in [rules(Some(&both)), rules(None)] {
        assert!(text.contains("Follow what `docs/DESIGN.md` says on how it is protected"));
    }
}
