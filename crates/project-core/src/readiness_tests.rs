use super::*;
use crate::guardrails::Answer;
use std::path::PathBuf;
use std::process::Command;

struct Fix {
    tmp: tempfile::TempDir,
}

impl Fix {
    fn new() -> Fix {
        let f = Fix {
            tmp: tempfile::tempdir().unwrap(),
        };
        f.git(&["init", "-q"]);
        f
    }
    fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }
    fn git(&self, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(self.tmp.path())
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .status()
            .unwrap();
        assert!(ok.success());
    }
    fn put(&self, rel: &str, text: &str) {
        let at = self.tmp.path().join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    fn project(&self) -> Project {
        Project {
            path: self.root().to_string_lossy().into_owned(),
            git: true,
            ..Default::default()
        }
    }
    fn need(&self, id: &str) -> Need {
        one(&read(&self.project(), None), id)
    }
}

fn one(all: &[Need], id: &str) -> Need {
    all.iter().find(|n| n.id == id).unwrap().clone()
}

#[test]
fn the_questions_and_the_checks_are_the_same_list_in_the_same_order() {
    let asked: serde_json::Value = serde_json::from_str(include_str!("readiness.json")).unwrap();
    let ids: Vec<&str> = asked
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    let f = Fix::new();
    let mut p = f.project();
    p.remote = Some("https://github.com/o/r".into());
    let all = read(&p, None);
    assert_eq!(all.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ids);
    let required = asked.as_array().unwrap().iter();
    // the nine the owner decided on 2026-12-24
    assert_eq!(required.filter(|q| q["required"] == true).count(), 9);
    // elsewhere than on GitHub, what only GitHub has is not asked for
    p.remote = Some("https://example.com/o/r".into());
    let other = read(&p, None);
    for id in ["protected", "reviewers", "alerts"] {
        assert!(!other.iter().any(|n| n.id == id));
    }
    p.remote_only = true;
    assert!(read(&p, None).is_empty());
}

#[test]
fn an_empty_project_has_nothing_met() {
    let f = Fix::new();
    assert!(read(&f.project(), None).iter().all(|n| n.state != Met));
}

#[test]
fn a_design_document_needs_a_heading_for_each_part() {
    let f = Fix::new();
    assert_eq!(f.need("purpose").state, Missing);
    f.put("docs/Design.md", "# Shop\n## Non-goals\n");
    let n = f.need("purpose");
    assert_eq!(
        (n.state, n.found),
        (Missing, vec!["docs/Design.md".to_string()])
    );
    assert!(n.detail.ends_with("what it is for, or on who uses it"));
    f.put(
        "docs/Design.md",
        "# Shop\n## Goals and non-goals\n```\n# Who uses it\n```\n",
    );
    assert!(f
        .need("purpose")
        .detail
        .ends_with("no heading on who uses it"));
    // another file that has them all is taken
    f.put(
        "PRD.md",
        "# What it is for\n# Users\n# What it will not do\n",
    );
    let n = f.need("purpose");
    assert_eq!((n.state, n.found), (Met, vec!["PRD.md".to_string()]));
}

#[test]
fn every_goal_needs_its_check() {
    let goal = |check: Option<&str>| crate::goals::Goal {
        id: "G1".into(),
        text: "x".into(),
        check: check.map(String::from),
        file: "GOALS.md".into(),
        line: 1,
    };
    let f = Fix::new();
    let mut p = f.project();
    p.goals.list = vec![goal(Some("it opens")), goal(None)];
    let n = one(&read(&p, None), "success");
    assert_eq!(
        (n.state, n.detail.as_str()),
        (Missing, "1 of 2 goals has no success check")
    );
    p.goals.list.pop();
    assert_eq!(one(&read(&p, None), "success").state, Met);
}

#[test]
fn only_an_ignore_file_in_the_repository_covers_secrets_and_a_committed_one_is_found() {
    let f = Fix::new();
    assert_eq!(f.need("secrets").state, Missing);
    // a rule that only this copy has
    f.put(".git/info/exclude", ".env*\n");
    assert_eq!(f.need("secrets").state, Missing);
    f.put(".gitignore", ".env\n");
    assert_eq!(f.need("secrets").state, Missing);
    f.put(".gitignore", ".env*\n!.env.production\n");
    assert_eq!(f.need("secrets").state, Missing);
    // covered, but where they are kept is still a question
    f.put(".gitignore", ".env\n.env.*\n!.env.example\n");
    assert_eq!(f.need("secrets").state, NotChecked);
    f.put(".env", "KEY=1\n");
    f.git(&["add", "-f", ".env"]);
    let n = f.need("secrets");
    assert_eq!((n.state, n.found), (Missing, vec![".env".to_string()]));
    let mut p = f.project();
    p.git = false;
    assert_eq!(one(&read(&p, None), "secrets").state, NotChecked);
}

#[test]
fn rules_for_one_tool_are_not_rules_for_all() {
    let f = Fix::new();
    f.put("CLAUDE.md", "Be careful.\n");
    assert!(f.need("agentRules").detail.contains("no AGENTS.md"));
    f.put("AGENTS.md", " \n");
    assert_eq!(f.need("agentRules").state, Missing);
    f.put("AGENTS.md", "Run the tests.\n");
    assert_eq!(f.need("agentRules").state, Met);
}

#[test]
fn a_workflow_is_told_from_its_trigger_and_its_jobs() {
    let on = "on:\n  push:\n  pull_request:\n    paths: [\"tests/**\"]\n";
    assert_eq!(
        workflow(&format!("{on}jobs:\n  a:\n    run: npm run build\n")),
        (true, false)
    );
    assert_eq!(
        workflow(&format!("{on}jobs:\n  a:\n    run: npm run test:ui\n")),
        (true, true)
    );
    assert_eq!(
        workflow("on:\n- pull_request\njobs:\n  a:\n    run: cargo test\n"),
        (true, true)
    );
    assert_eq!(
        workflow("\"on\": [push, pull_request]\njobs: {}\n"),
        (true, false)
    );
    // another trigger, a comment and a later mention are not the trigger
    let no = "on:\n  pull_request_target:\n  # pull_request:\njobs:\n  a:\n    if: github.event_name == 'pull_request'\n    run: pytest\n";
    assert_eq!(workflow(no), (false, true));

    let f = Fix::new();
    assert_eq!(f.need("tests").state, Missing);
    f.put(".github/workflows/a.yml", on);
    assert_eq!(f.need("tests").state, NotChecked);
    f.put(
        ".github/workflows/b.yaml",
        &format!("{on}jobs:\n  a:\n    run: go test ./...\n"),
    );
    let n = f.need("tests");
    assert_eq!(
        (n.state, n.found),
        (Met, vec![".github/workflows/b.yaml".to_string()])
    );
}

#[test]
fn what_github_did_not_say_is_not_checked() {
    let f = Fix::new();
    let mut p = f.project();
    p.remote = Some("git@github.com:o/r.git".into());
    let with = |states: &[(&'static str, &'static str)]| Guardrails {
        answers: states
            .iter()
            .map(|(id, state)| Answer {
                id,
                state,
                detail: String::new(),
                cause: "",
            })
            .collect(),
        ..Default::default()
    };
    let states = |g: &Guardrails| {
        let all = read(&p, Some(g));
        (one(&all, "protected").state, one(&all, "alerts").state)
    };
    assert_eq!(states(&with(&[])), (NotChecked, NotChecked));
    let mut g = with(&[
        ("protected", "yes"),
        ("secretScanning", "yes"),
        ("pushProtection", "yes"),
        ("dependencyAlerts", "unknown"),
    ]);
    assert_eq!(states(&g), (Met, NotChecked));
    g.answers[3].state = "yes";
    assert_eq!(states(&g), (Met, Met));
    g.answers[1].state = "no";
    g.answers[0].state = "no";
    assert_eq!(states(&g), (Missing, Missing));
}

#[test]
fn tools_are_met_only_when_listed_and_found() {
    let f = Fix::new();
    f.put("Cargo.toml", "");
    f.put("package.json", "{}");
    assert_eq!(f.need("tools").state, NotChecked);
    let k = f.need("kind");
    assert_eq!((k.state, k.found.len()), (NotChecked, 2));
    f.put(
        ".agentic/project.toml",
        "schema = 1\n[[tools]]\nname = \"figma\"\nkind = \"mcp\"\n",
    );
    f.put(
        ".mcp.json",
        r#"{"mcpServers":{"figma":{"command":"no-such-program-here"}}}"#,
    );
    let n = f.need("tools");
    assert_eq!((n.state, n.found), (Missing, vec!["figma".to_string()]));
    f.put(".mcp.json", r#"{"mcpServers":{"figma":{"command":"git"}}}"#);
    assert_eq!(f.need("tools").state, Met);
}

#[test]
fn a_licence_matters_only_for_public_code() {
    let f = Fix::new();
    let mut p = f.project();
    let state = |p: &Project| one(&read(p, None), "licence").state;
    assert_eq!(state(&p), NotChecked);
    p.github_visibility = Visibility::Private;
    assert_eq!(state(&p), Met);
    p.github_visibility = Visibility::Public;
    assert_eq!(state(&p), Missing);
    f.put("LICENSE", "MIT");
    assert_eq!(state(&p), Met);
}

#[test]
fn reviewers_come_from_the_file_github_uses() {
    let f = Fix::new();
    let mut p = f.project();
    p.remote = Some("https://github.com/o/r".into());
    let state = || one(&read(&p, None), "reviewers").state;
    assert_eq!(state(), Missing);
    f.put("CODEOWNERS", "* @o\n");
    assert_eq!(state(), Met);
    f.put(".github/CODEOWNERS", "# nobody yet\n");
    assert_eq!(state(), Missing);
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_project_is_not_followed() {
    let away = tempfile::tempdir().unwrap();
    std::fs::write(away.path().join("AGENTS.md"), "x").unwrap();
    std::fs::write(
        away.path().join("design.md"),
        "# Goals\n# Users\n# Non-goals\n",
    )
    .unwrap();
    let f = Fix::new();
    let link = |to: PathBuf, rel: &str| std::os::unix::fs::symlink(to, f.root().join(rel)).unwrap();
    link(away.path().join("AGENTS.md"), "AGENTS.md");
    link(away.path().to_path_buf(), "docs");
    assert_eq!(f.need("agentRules").state, Missing);
    assert_eq!(f.need("purpose").state, Missing);
}

#[test]
fn a_scan_has_the_list_sees_its_files_change_and_shares_no_names() {
    let f = Fix::new();
    f.put("PRD.md", "# Goals\n# Users\n# Non-goals\n");
    let p = crate::scan::scan_with(&f.root().to_string_lossy(), crate::scan::Github::Off).unwrap();
    assert_eq!(one(&p.readiness, "purpose").state, Met);
    let shut = crate::share::redact(&p);
    assert!(shut.readiness.iter().all(|n| n.found.is_empty()));
    assert_eq!(shut.readiness.len(), p.readiness.len());
    let watched = crate::scan::watched_files(&f.root());
    for w in ["PRD.md", ".gitignore", "AGENTS.md"] {
        assert!(watched.contains(&w.to_string()));
    }
}
