//! The classifier against every fingerprint fixture, and the rules for combining signals.

use project_core::agents::{
    classify, Account, Agent, Classification, Confidence, Kind, Role, Signal, Signals, Trailer,
};
use serde_json::Value;
use std::{fs, path::PathBuf};

fn expected_confidence(case: &str) -> Confidence {
    match case {
        "claude-pr-session-link"
        | "claude-pr-branch-prefix"
        | "claude-branch-prefix"
        | "cursor-pr-link" => Confidence::Medium,
        "copilot-pr-via-app" => Confidence::Low,
        c if c.contains("-synthetic-") => Confidence::Low,
        _ => Confidence::High,
    }
}

#[test]
fn every_fixture_case_is_classified_as_surveyed() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agents");
    let mut cases = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let agent = match file["agent"].as_str().unwrap() {
            "claude" => Some(Agent::Claude),
            "codex" => Some(Agent::Codex),
            "copilot" => Some(Agent::Copilot),
            "cursor" => Some(Agent::Cursor),
            "devin" => Some(Agent::Devin),
            "human" | "bot" => None,
            other => panic!("unknown fixture label {other}"),
        };
        for case in file["cases"].as_array().unwrap() {
            let id = case["case"].as_str().unwrap();
            let kind: Kind = serde_json::from_value(case["kind"].clone()).unwrap();
            let signals: Signals = serde_json::from_value(case["signals"].clone())
                .unwrap_or_else(|e| panic!("{id}: {e}"));
            let got = classify(kind, &signals);
            cases += 1;
            assert!(!got.conflict, "{id}");
            let role = match case["role"].as_str().unwrap() {
                "authored" => Role::Authored,
                "involved" => Role::Involved,
                "none" => {
                    assert!(got.agents.is_empty(), "{id}: {got:?}");
                    continue;
                }
                other => panic!("{id}: unknown role {other}"),
            };
            assert_eq!(got.agents.len(), 1, "{id}: {got:?}");
            let a = &got.agents[0];
            assert_eq!(Some(a.agent), agent, "{id}");
            assert_eq!(a.role, role, "{id}");
            assert_eq!(a.confidence, expected_confidence(id), "{id}");
            assert!(!a.signals.is_empty(), "{id}");
        }
    }
    assert!(cases >= 40, "only {cases} cases read");
}

fn trailer(name: &str, email: Option<&str>) -> Signals {
    Signals {
        trailers: vec![Trailer {
            key: "Co-Authored-By".into(),
            name: Some(name.into()),
            email: email.map(Into::into),
        }],
        ..Signals::default()
    }
}

fn account(login: &str, account_type: &str) -> Option<Account> {
    Some(Account {
        login: Some(login.into()),
        account_type: account_type.into(),
    })
}

fn summary(c: &Classification) -> Vec<(Agent, Role, Confidence)> {
    c.agents
        .iter()
        .map(|a| (a.agent, a.role, a.confidence))
        .collect()
}

#[test]
fn full_width_at_sign_and_case_still_match() {
    for email in ["noreply\u{ff20}anthropic.com", "NoReply@Anthropic.com"] {
        let got = classify(Kind::Commit, &trailer("Claude", Some(email)));
        assert_eq!(
            summary(&got),
            [(Agent::Claude, Role::Authored, Confidence::High)],
            "{email}"
        );
    }
}

#[test]
fn people_and_unknown_bots_are_not_agents() {
    for signals in [
        trailer("Claude", Some("claude@example.test")),
        trailer("Claude Martin", None),
        trailer("Claude Opus", Some("opus@example.test")),
        trailer("Someone", Some("x+copilot@users.noreply.github.com")),
        Signals {
            author: account("claudette", "User"),
            branch: Some("feature/claude/notes".into()),
            app_slug: Some("some-other-app".into()),
            ..Signals::default()
        },
        Signals {
            author: account("renovate[bot]", "Bot"),
            ..Signals::default()
        },
        Signals {
            author: account("Copilot", "User"),
            ..Signals::default()
        },
        Signals::default(),
    ] {
        let got = classify(Kind::Commit, &signals);
        assert_eq!(got, Classification::default(), "{signals:?}");
    }
}

#[test]
fn a_model_name_without_an_address_is_a_weaker_match() {
    let got = classify(Kind::Commit, &trailer("Claude Opus 9", None));
    assert_eq!(
        summary(&got),
        [(Agent::Claude, Role::Authored, Confidence::Medium)]
    );
}

#[test]
fn two_claimed_authors_are_a_conflict_and_both_are_kept() {
    let mut s = trailer("Claude Sonnet", Some("noreply@anthropic.com"));
    s.branch = Some("codex/x".into());
    let got = classify(Kind::PullRequest, &s);
    assert!(got.conflict);
    assert_eq!(
        summary(&got),
        [
            (Agent::Claude, Role::Authored, Confidence::High),
            (Agent::Codex, Role::Authored, Confidence::Low),
        ]
    );
}

#[test]
fn an_author_and_a_reviewer_are_not_a_conflict() {
    let s = Signals {
        branch: Some("claude/x".into()),
        author: account("copilot-pull-request-reviewer[bot]", "Bot"),
        ..Signals::default()
    };
    let got = classify(Kind::PullRequest, &s);
    assert!(!got.conflict);
    assert_eq!(
        summary(&got),
        [
            (Agent::Claude, Role::Authored, Confidence::Medium),
            (Agent::Copilot, Role::Involved, Confidence::High),
        ]
    );
}

#[test]
fn involvement_does_not_raise_authorship_confidence() {
    let s = Signals {
        branch: Some("copilot/x".into()),
        app_slug: Some("copilot-pull-request-reviewer".into()),
        ..Signals::default()
    };
    let got = classify(Kind::PullRequest, &s);
    assert_eq!(
        summary(&got),
        [(Agent::Copilot, Role::Authored, Confidence::Low)]
    );
    let signals: Vec<Signal> = got.agents[0].signals.iter().map(|m| m.signal).collect();
    assert_eq!(signals, [Signal::BranchPrefix, Signal::App]);
}

#[test]
fn a_review_or_check_is_never_authorship() {
    let s = Signals {
        author: account("claude", "User"),
        ..Signals::default()
    };
    assert_eq!(
        summary(&classify(Kind::Review, &s)),
        [(Agent::Claude, Role::Involved, Confidence::High)]
    );
    let s = Signals {
        check_app_slug: Some("claude".into()),
        ..Signals::default()
    };
    assert_eq!(
        summary(&classify(Kind::PullRequest, &s)),
        [(Agent::Claude, Role::Involved, Confidence::Medium)]
    );
}

#[test]
fn committing_anothers_work_is_involvement() {
    let s = Signals {
        author: account("someone", "User"),
        committer: account("cursoragent", "User"),
        committer_email: Some("cursoragent@cursor.com".into()),
        ..Signals::default()
    };
    assert_eq!(
        summary(&classify(Kind::Commit, &s)),
        [(Agent::Cursor, Role::Involved, Confidence::High)]
    );
}

#[test]
fn a_trailer_naming_an_unsurveyed_agent_is_a_low_match() {
    for (name, email, agent, role) in [
        (
            "Codex",
            Some("codex@example.test"),
            Agent::Codex,
            Role::Authored,
        ),
        (
            "chatgpt-codex-connector[bot]",
            None,
            Agent::Codex,
            Role::Authored,
        ),
        ("Devin AI", None, Agent::Devin, Role::Authored),
        (
            "Devin",
            Some("1+devin-ai-integration[bot]@users.noreply.github.com"),
            Agent::Devin,
            Role::Authored,
        ),
        ("Gemini", None, Agent::Gemini, Role::Authored),
        ("Antigravity", None, Agent::Antigravity, Role::Authored),
        (
            "Google Antigravity",
            Some("x@example.test"),
            Agent::Antigravity,
            Role::Authored,
        ),
        ("Grok Build", None, Agent::Grok, Role::Authored),
        (
            "grok build",
            Some("x@example.test"),
            Agent::Grok,
            Role::Authored,
        ),
        // as reported on the Cursor forum: not Cursor, whose address it is
        (
            "Grok Build",
            Some("cursoragent@cursor.com"),
            Agent::Grok,
            Role::Authored,
        ),
        ("aider", None, Agent::Aider, Role::Authored),
        (
            "aider (some-model)",
            Some("aider@example.test"),
            Agent::Aider,
            Role::Authored,
        ),
        ("Copilot", None, Agent::Copilot, Role::Involved),
        ("Cursor Agent", None, Agent::Cursor, Role::Authored),
    ] {
        let got = classify(Kind::Commit, &trailer(name, email));
        assert_eq!(summary(&got), [(agent, role, Confidence::Low)], "{name}");
    }
}

#[test]
fn other_names_with_cursors_address_are_still_cursor() {
    for name in ["Cursor Agent", "Cursor", "Grok"] {
        let got = classify(Kind::Commit, &trailer(name, Some("cursoragent@cursor.com")));
        assert_eq!(
            summary(&got),
            [(Agent::Cursor, Role::Authored, Confidence::High)],
            "{name}"
        );
    }
}

/// The names in saved and exported data. The old ones have to stay readable.
#[test]
fn each_agent_has_its_name_in_data() {
    for (name, agent) in [
        ("aider", Agent::Aider),
        ("antigravity", Agent::Antigravity),
        ("claude", Agent::Claude),
        ("codex", Agent::Codex),
        ("copilot", Agent::Copilot),
        ("cursor", Agent::Cursor),
        ("devin", Agent::Devin),
        ("gemini", Agent::Gemini),
        ("grok", Agent::Grok),
    ] {
        assert_eq!(serde_json::to_value(agent).unwrap(), name);
        assert_eq!(serde_json::from_value::<Agent>(name.into()).unwrap(), agent);
    }
}

#[test]
fn a_person_whose_name_resembles_an_agent_is_not_one() {
    for (name, email) in [
        ("Devin", None),
        ("Devin Jones", Some("devin@example.test")),
        ("Gemini Jones", None),
        ("Aider Jones", None),
        ("Grok", None),
        ("Grok Builder", Some("grok@example.test")),
        ("Ann Grok Build", None),
        ("Antigravity Jones", None),
        ("Antigravity Labs", Some("labs@example.test")),
        ("Copilot", Some("copilot@example.test")),
        ("Cursor Agent", Some("agent@example.test")),
        (
            "Someone",
            Some("x+devin-ai-integration[bot]@users.noreply.github.com"),
        ),
    ] {
        let got = classify(Kind::Commit, &trailer(name, email));
        assert_eq!(got, Classification::default(), "{name}");
    }
}

#[test]
fn the_footer_away_from_a_claude_branch_is_a_weaker_match() {
    let s = Signals {
        has_generated_footer: true,
        ..Signals::default()
    };
    assert_eq!(
        summary(&classify(Kind::PullRequest, &s)),
        [(Agent::Claude, Role::Authored, Confidence::Medium)]
    );
}
