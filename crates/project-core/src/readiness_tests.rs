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
        one(&read(&self.project(), None, Some(&Survey::default())), id)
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
    // with personal data, so that the two needs that come with it are there
    let own: Survey = serde_json::from_str(
        r#"{"accepted":null,"answers":{"data":{"choice":"both","text":null,"at":""}},"aside":{}}"#,
    )
    .unwrap();
    let all = read(&p, None, Some(&own));
    assert_eq!(all.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ids);
    let required = asked.as_array().unwrap().iter();
    // the nine the owner decided on 2026-12-24, and two more with personal data or payments
    assert_eq!(required.filter(|q| q["required"] == true).count(), 11);
    let plain = read(&p, None, Some(&Survey::default()));
    assert!(!plain
        .iter()
        .any(|n| n.id.starts_with("dataC") || n.id.starts_with("dataA")));
    // elsewhere than on GitHub, what only GitHub has is not asked for
    p.remote = Some("https://example.com/o/r".into());
    let other = read(&p, None, Some(&Survey::default()));
    for id in ["protected", "reviewers", "alerts"] {
        assert!(!other.iter().any(|n| n.id == id));
    }
    p.remote_only = true;
    assert!(read(&p, None, Some(&Survey::default())).is_empty());
}

#[test]
fn an_empty_project_has_nothing_met() {
    let f = Fix::new();
    assert!(read(&f.project(), None, Some(&Survey::default()))
        .iter()
        .all(|n| n.state != Met));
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
    let f = Fix::new();
    assert_eq!(f.need("success").state, Missing);
    f.put("GOALS.md", "- G1: Fast. Success check: 1 s\n- G2: Nice\n");
    let n = f.need("success");
    assert_eq!(
        (n.state, n.detail.as_str()),
        (Missing, "1 of 2 goals has no success check")
    );
    // a row without an id may be a goal, so it is not left out in silence
    f.put(
        "GOALS.md",
        "- G1: Fast. Success check: 1 s\n- Nice\n- Small\n",
    );
    let n = f.need("success");
    assert_eq!(n.state, NotChecked);
    assert!(n.detail.starts_with("2 rows have no id"));
    f.put("GOALS.md", "- G1: Fast. Success check: 1 s\n");
    assert_eq!(f.need("success").state, Met);
    f.put("GOALS.md", &"x".repeat(MAX_BYTES as usize + 1));
    assert_eq!(f.need("success").state, NotChecked);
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
    assert_eq!(
        one(&read(&p, None, Some(&Survey::default())), "secrets").state,
        NotChecked
    );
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
        let all = read(&p, Some(g), Some(&Survey::default()));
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
    let state = |p: &Project| one(&read(p, None, Some(&Survey::default())), "licence").state;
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
    let state = || one(&read(&p, None, Some(&Survey::default())), "reviewers").state;
    assert_eq!(state(), Missing);
    f.put("CODEOWNERS", "* @o\n");
    assert_eq!(state(), Met);
    f.put(".github/CODEOWNERS", "# nobody yet\n");
    assert_eq!(state(), Missing);
    f.put(".github/CODEOWNERS", "* # @o later\n/docs/\n");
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

#[test]
fn headings_about_other_things_do_not_count() {
    let gaps = |rest: &str| -> Vec<&str> {
        let gaps = uncovered(&format!("# Overview\n{rest}"));
        gaps.iter().map(|g| g.words()).collect()
    };
    let all = vec!["who uses it", "what it will not do"];
    assert_eq!(
        gaps("## User interface\n## API rate limits\n## When sync does not start\n## What to do if it does not start\n"),
        all
    );
    for not in [
        "## 4. Non-goals",
        "## Out of scope",
        "## Limits",
        "## What the app won't do",
        "## What it is not",
        "## We will not",
        "## Won't do",
        "## 3. Not doing",
    ] {
        assert_eq!(gaps(&format!("## Target users\n{not}\n")), [""; 0], "{not}");
    }
}

#[test]
fn only_a_mention_of_tests_is_one() {
    let says = |run: &str| {
        workflow(&format!(
            "on: pull_request\njobs:\n  a:\n    steps:\n      - run: {run}\n"
        ))
        .1
    };
    for no in [
        "test -z \"$(gofmt -l .)\"",
        "npm run build && test -f dist/index.html",
        "if test -n \"$A\"; then make; fi",
        "echo \"no tests yet\"",
    ] {
        assert!(!says(no), "{no}");
    }
    for yes in [
        "cargo test --workspace",
        "npm test -- --run",
        "go test -v ./...",
        "echo start && pytest",
        "make test",
    ] {
        assert!(says(yes), "{yes}");
    }
}

#[test]
fn a_secret_file_in_a_subfolder_is_found_and_a_folder_of_that_name_is_not_one() {
    let f = Fix::new();
    f.put(".gitignore", ".env\n.env.*\n");
    f.put(".env/bin/python", "");
    f.git(&["add", "-f", "."]);
    assert_eq!(f.need("secrets").state, NotChecked);
    f.put("server/.env.local", "KEY=1\n");
    f.git(&["add", "-f", "server"]);
    let n = f.need("secrets");
    assert_eq!(
        (n.state, n.found),
        (Missing, vec!["server/.env.local".to_string()])
    );
}

#[test]
fn a_cut_list_is_never_missing() {
    let f = Fix::new();
    for n in 0..=MAX_WORKFLOWS {
        f.put(&format!(".github/workflows/{n}.yml"), "on: push\n");
    }
    assert_eq!(f.need("tests").state, NotChecked);
    std::fs::remove_file(f.root().join(".github/workflows/0.yml")).unwrap();
    assert_eq!(f.need("tests").state, Missing);
    for n in 0..MAX_ENTRIES {
        f.put(&format!("docs/{n}"), "");
    }
    assert_eq!(f.need("purpose").state, Missing);
    f.put("docs/more", "");
    assert_eq!(f.need("purpose").state, NotChecked);
}

#[test]
fn licence_files_go_by_their_usual_names() {
    for (name, is) in [
        ("LICENSE-APACHE-2.0", true),
        ("MIT-LICENSE.txt", true),
        ("UNLICENSE", true),
        ("LICENSE.MIT", true),
        ("LICENSE.markdown", true),
        ("LICENSES/MIT.txt", true),
        ("license-header.js", false),
        ("license.config.js", false),
        ("license-header.txt", false),
    ] {
        let f = Fix::new();
        f.put(name, "x");
        assert_eq!(!licence_files(&f.root()).0.is_empty(), is, "{name}");
    }
}

#[test]
fn a_log_that_could_not_be_read_is_not_missing() {
    let f = Fix::new();
    let long = "x".repeat(MAX_BYTES as usize + 1);
    assert_eq!(f.need("risks").state, Missing);
    f.put("RISKS.md", &long);
    assert_eq!(f.need("risks").state, NotChecked);
    f.put(
        ".agentic/project.toml",
        "schema = 1\n[[trackers]]\npath = \"docs/adr.md\"\nkind = \"decisions\"\n",
    );
    f.put("docs/adr.md", &long);
    let p = Project {
        manifest: crate::manifest::read(&f.root()),
        ..f.project()
    };
    assert_eq!(
        one(&read(&p, None, Some(&Survey::default())), "decisions").state,
        NotChecked
    );
}

#[test]
fn secrets_are_met_only_by_an_answer_and_a_gitignore() {
    let f = Fix::new();
    let own: Survey = serde_json::from_str(
        r#"{"accepted":"x","answers":{"secrets":{"choice":"env","text":null,"at":""}},"aside":{}}"#,
    )
    .unwrap();
    let state = || one(&read(&f.project(), None, Some(&own)), "secrets").state;
    assert_eq!(state(), Missing);
    f.put(".gitignore", ".env\n.env.*\n");
    assert_eq!(state(), Met);
    assert_eq!(f.need("secrets").state, NotChecked);
}

#[test]
fn a_saved_sentence_is_said_to_be_one_and_an_empty_risk_file_is_named() {
    let f = Fix::new();
    let own: Survey = serde_json::from_str(
        r#"{"accepted":null,"answers":{"tools":{"choice":"some","text":null,"names":["check the repo as it has the dependencies it needs"],"at":""}},"aside":{}}"#,
    )
    .unwrap();
    let tools = one(&read(&f.project(), None, Some(&own)), "tools");
    assert_eq!(tools.state, NotChecked);
    assert!(tools.detail.contains("is a sentence"), "{}", tools.detail);
    f.put("RISKS.md", "| Risk | Status |\n|---|---|\n");
    let risks = f.need("risks");
    assert_eq!(risks.state, Missing);
    assert_eq!(risks.detail, "RISKS.md has nothing written in it yet");
    assert_eq!(f.need("decisions").detail, "None were found");
}
