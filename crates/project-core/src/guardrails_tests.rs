use super::*;
use crate::landed::Answer as Said;
use std::collections::HashMap;
use std::sync::Mutex;

const REPO: &str = "repos/o/app";
const RULES: &str = "repos/o/app/rules/branches/main?per_page=100";
const BRANCH: &str = "repos/o/app/branches/main";
const ALERTS: &str = "repos/o/app/vulnerability-alerts";

/// What GitHub answers: a body, or what `gh` prints when it refuses.
struct Hub {
    replies: HashMap<String, Result<String, String>>,
    asked: Mutex<Vec<Vec<String>>>,
}

fn rule(kind: &str, id: u64, parameters: Value) -> Value {
    json!({"type": kind, "ruleset_id": id, "parameters": parameters})
}

/// A repository with everything on, seen by an administrator who is in no bypass list.
fn good() -> Hub {
    let mut h = Hub {
        replies: HashMap::new(),
        asked: Mutex::new(vec![]),
    };
    h.set(REPO, info(true, "enabled"));
    h.set(
        RULES,
        json!([
            rule("deletion", 7, Value::Null),
            rule("non_fast_forward", 7, Value::Null),
            rule("pull_request", 7, json!({})),
            rule(
                "required_status_checks",
                7,
                json!({"required_status_checks": [{"context": "test"}, {"context": "lint"}]})
            ),
            rule("copilot_code_review", 9, json!({})),
        ]),
    );
    h.set(
        BRANCH,
        json!({"protected": true, "protection": {"enabled": false, "required_status_checks": {"contexts": [], "enforcement_level": "off"}}}),
    );
    h.set(
        "repos/o/app/rulesets/7",
        json!({"current_user_can_bypass": "never", "bypass_actors": []}),
    );
    h.replies.insert(ALERTS.into(), Ok(String::new()));
    h
}

fn info(admin: bool, scan: &str) -> Value {
    json!({
        "full_name": "o/app", "default_branch": "main", "permissions": {"admin": admin},
        "security_and_analysis": {"secret_scanning": {"status": scan}, "secret_scanning_push_protection": {"status": scan}},
    })
}

impl Hub {
    fn set(&mut self, endpoint: &str, body: Value) {
        self.replies.insert(endpoint.into(), Ok(body.to_string()));
    }
    fn refuse(&mut self, endpoint: &str, said: &str) {
        self.replies.insert(endpoint.into(), Err(said.into()));
    }
    fn read(&self) -> Result<Guardrails, &'static str> {
        let gh = |args: &[&str], _: u64, _: u64| {
            let mut asked = self.asked.lock().unwrap();
            asked.push(args.iter().map(|a| a.to_string()).collect());
            let reply = self.replies.get(*args.last().unwrap());
            let reply = reply
                .cloned()
                .unwrap_or(Err("gh: Not Found (HTTP 404)".into()));
            Some(Said {
                success: reply.is_ok(),
                stdout: reply.clone().unwrap_or_default(),
                stderr: reply.err().unwrap_or_default(),
                truncated: false,
            })
        };
        read_with(&gh, "o/app")
    }
    fn states(&self) -> Vec<&'static str> {
        let g = self.read().unwrap();
        let ids: Vec<_> = g.answers.iter().map(|a| a.id).collect();
        assert_eq!(ids, QUESTIONS);
        g.answers.iter().map(|a| a.state).collect()
    }
    fn of(&self, id: &str) -> Answer {
        let g = self.read().unwrap();
        g.answers.into_iter().find(|a| a.id == id).unwrap()
    }
}

#[test]
fn a_guarded_repository_is_yes_all_the_way() {
    let h = good();
    assert_eq!(h.states(), ["yes"; 7]);
    let g = h.read().unwrap();
    assert_eq!(g.checks, ["test", "lint"]);
    assert_eq!((g.you_bypass, g.admin), (Some(false), Some(true)));
    assert_eq!(h.of("protected").detail, "Blocks force pushes and deletion");
}

#[test]
fn only_get_queries_are_made() {
    let h = good();
    h.read().unwrap();
    for args in h.asked.lock().unwrap().iter() {
        let fixed = ["api", "--hostname", "github.com", "--method", "GET"];
        assert_eq!(args[..5], fixed);
        assert_eq!(args.len(), 6, "{args:?}");
        assert!(args[5].starts_with("repos/o/app"));
    }
}

#[test]
fn nothing_on_is_no() {
    let mut h = good();
    h.set(REPO, info(true, "disabled"));
    h.set(RULES, json!([rule("copilot_code_review", 9, json!({}))]));
    h.set(BRANCH, json!({"protected": false}));
    h.replies.remove(ALERTS);
    assert_eq!(h.states(), ["no"; 7]);
}

#[test]
fn rules_that_run_something_count_as_checks_and_a_queue_takes_only_pull_requests() {
    let mut h = good();
    h.set(RULES, json!([rule("workflows", 7, json!({}))]));
    assert_eq!(h.states()[..4], ["yes", "no", "yes", "yes"]);
    h.set(RULES, json!([rule("merge_queue", 7, json!({}))]));
    assert_eq!(h.states()[..4], ["yes", "yes", "no", "yes"]);
}

#[test]
fn rules_that_leave_the_branch_open_do_not_protect_it() {
    for weak in ["required_linear_history", "required_signatures", "deletion"] {
        let mut h = good();
        h.set(RULES, json!([rule(weak, 7, json!({}))]));
        assert_eq!(h.of("protected").state, "no", "{weak}");
        assert_eq!(h.of("protected").detail, STILL_OPEN);
    }
}

#[test]
fn a_refused_or_strange_answer_is_never_yes_or_no() {
    for broken in [RULES, BRANCH] {
        for said in ["gh: Bad gateway (HTTP 502)", "gh: Not Found (HTTP 404)"] {
            let mut h = good();
            h.refuse(broken, said);
            assert_eq!(h.states()[..4], ["unknown"; 4], "{broken}");
        }
        let mut h = good();
        h.set(broken, json!({"message": "?"}));
        assert_eq!(h.states()[..4], ["unknown"; 4], "{broken}");
    }
    let mut h = good();
    h.set(
        RULES,
        Value::Array(vec![rule("pull_request", 7, json!({})); 100]),
    );
    assert_eq!(h.states()[..4], ["unknown"; 4], "may be cut short");
    // the scans were answered on their own
    assert_eq!(h.states()[4..], ["yes"; 3]);
}

#[test]
fn someone_who_is_no_administrator_is_told_less() {
    let mut h = good();
    h.set(
        REPO,
        json!({"full_name": "o/app", "default_branch": "main", "permissions": {"admin": false}, "security_and_analysis": null}),
    );
    h.set(
        "repos/o/app/rulesets/7",
        json!({"current_user_can_bypass": "never"}),
    );
    h.replies.remove(ALERTS);
    assert_eq!(
        h.states(),
        ["yes", "yes", "yes", "unknown", "unknown", "unknown", "unknown"]
    );
    // it is known that this login can not
    assert_eq!(h.read().unwrap().you_bypass, Some(false));
}

#[test]
fn a_bypass_for_this_login_is_said_first() {
    let mut h = good();
    let admins = json!([{"actor_type": "RepositoryRole", "actor_id": 5}, {"actor_type": "Team", "actor_id": 3}]);
    h.set(
        "repos/o/app/rulesets/7",
        json!({"current_user_can_bypass": "pull_requests_only", "bypass_actors": admins}),
    );
    let a = h.of("noBypass");
    assert_eq!(a.state, "no");
    assert_eq!(a.detail, "This gh login can merge a pull request without meeting the rules. Named in the bypass lists: a team, administrators");
    assert_eq!(h.read().unwrap().you_bypass, Some(true));
    h.set(
        "repos/o/app/rulesets/7",
        json!({"current_user_can_bypass": "always"}),
    );
    assert_eq!(
        h.of("noBypass").detail,
        "This gh login can get around the rules"
    );
}

#[test]
fn an_unread_ruleset_leaves_the_bypass_open() {
    let mut h = good();
    h.replies.remove("repos/o/app/rulesets/7");
    assert_eq!(h.of("noBypass").state, "unknown");
    assert_eq!(h.read().unwrap().you_bypass, None);
}

fn classic(h: &mut Hub, protection: Option<Value>) {
    h.set(RULES, json!([]));
    h.set(
        BRANCH,
        json!({"protected": true, "protection": {"enabled": true, "required_status_checks": {"contexts": ["test"], "enforcement_level": "non_admins"}}}),
    );
    if let Some(p) = protection {
        h.set("repos/o/app/branches/main/protection", p);
    }
}

#[test]
fn classic_protection_counts_too() {
    let mut h = good();
    let all = json!({"required_pull_request_reviews": {}, "enforce_admins": {"enabled": true}, "allow_force_pushes": {"enabled": false}, "allow_deletions": {"enabled": true}});
    classic(&mut h, Some(all));
    assert_eq!(h.states()[..4], ["yes"; 4]);
    assert_eq!(h.of("protected").detail, "Blocks force pushes");
    // administrators are not held to it, and this login is one
    let loose = json!({"enforce_admins": {"enabled": false}});
    classic(&mut h, Some(loose));
    assert_eq!(h.states()[..4], ["yes", "no", "yes", "no"]);
    assert_eq!(h.read().unwrap().you_bypass, Some(true));
    assert_eq!(h.of("noBypass").cause, "classic");
    let skips = json!({"required_pull_request_reviews": {"bypass_pull_request_allowances": {"users": [{"login": "x"}], "teams": []}}, "enforce_admins": {"enabled": true}});
    classic(&mut h, Some(skips));
    assert_eq!(h.of("noBypass").state, "no");
    assert_eq!(h.read().unwrap().you_bypass, None);
}

#[test]
fn hidden_classic_protection_is_unknown() {
    let mut h = good();
    classic(&mut h, None);
    assert_eq!(h.states()[..4], ["yes", "unknown", "yes", "unknown"]);
    // protected, and GitHub does not say how
    h.set(BRANCH, json!({"protected": true}));
    assert_eq!(h.states()[..4], ["unknown"; 4]);
}

#[test]
fn a_plan_without_rules_is_no() {
    let mut h = good();
    h.refuse(RULES, "gh: Upgrade to GitHub Pro or make this repository public to enable this feature. (HTTP 403)");
    h.set(BRANCH, json!({"protected": false}));
    assert_eq!(h.states()[..4], ["no"; 4]);
    assert_eq!(h.of("protected").detail, NOT_OFFERED);
    assert_eq!(h.of("noBypass").cause, "plan");
    // another refusal with the same number says nothing
    h.refuse(RULES, "gh: Resource not accessible (HTTP 403)");
    assert_eq!(h.states()[..4], ["unknown"; 4]);
}

#[test]
fn a_repository_that_can_not_be_read_says_why() {
    let mut h = good();
    h.refuse(REPO, "gh: Bad credentials (HTTP 401)");
    assert_eq!(h.read().unwrap_err(), "notSignedIn");
    h.refuse(REPO, "gh: API rate limit exceeded (HTTP 403)");
    assert_eq!(h.read().unwrap_err(), "rateLimited");
    let p = Project::default();
    assert_eq!(read(&p, false).answers, []);
    assert!(read(&p, false).note.is_some());
}

#[test]
fn only_a_known_answer_that_changed_is_recorded() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let data = tmp.path().join("data");
    let project = Project {
        path: dir.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let lines = || record::log_of(&data, &project).unwrap().events.len();
    let say = |answers: &[(&'static str, &'static str)], now: i64| {
        let mut g = Guardrails {
            slug: Some("o/app".into()),
            ..Default::default()
        };
        for (id, state) in answers {
            g.say(id, state, "");
        }
        save(&data, &project, &mut g, now);
        assert_eq!(g.warning, None);
        g.changes
    };
    // nothing known: no file is made
    assert_eq!(say(&[("protected", "unknown")], 100), []);
    assert!(!data.exists());
    assert_eq!(say(&[("protected", "yes"), ("checks", "yes")], 200), []);
    assert_eq!(lines(), 1);
    // the same, and an answer that is not known now
    assert_eq!(say(&[("protected", "yes"), ("checks", "unknown")], 300), []);
    assert_eq!(lines(), 1);
    let changes = say(&[("protected", "no"), ("checks", "yes")], 400);
    assert_eq!(lines(), 2);
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (
            changes[0].id.as_str(),
            changes[0].from.as_str(),
            changes[0].to.as_str()
        ),
        ("protected", "yes", "no")
    );
    // it stays listed when nothing can be asked
    assert_eq!(say(&[], 500), changes);
    let log = record::log_of(&data, &project).unwrap();
    let all = super::lines(&log, &|_| Ordering::Equal);
    assert_eq!(all[1].1, "default branch protected: no");
    // a range in which nothing changed still says how things stood
    let none = super::lines(&log, &|_| Ordering::Less);
    assert!(super::lines(&log, &|_| Ordering::Greater).is_empty());
    assert_eq!(none.len(), 1);
    assert_eq!(
        none[0].1,
        "(known before the range) checks required: yes, default branch protected: no"
    );
    // the folder points to another repository now: no answer of it changed
    let mut other = Guardrails {
        slug: Some("o/other".into()),
        ..Default::default()
    };
    other.say("protected", "yes", "");
    save(&data, &project, &mut other, 600);
    assert_eq!(other.changes, changes);
    let log = record::log_of(&data, &project).unwrap();
    let last = super::lines(&log, &|_| Ordering::Equal).pop().unwrap().1;
    assert_eq!(last, "another repository: default branch protected: yes");
    assert!(log.damaged.is_empty());
}

#[test]
fn a_line_with_another_answer_is_damaged() {
    assert!(valid(&json!({"answers": {"checks": "yes"}})));
    for bad in [
        json!({}),
        json!({"answers": {}}),
        json!({"answers": {"checks": "unknown"}}),
        json!({"answers": {"checks": true}}),
    ] {
        assert!(!valid(&bad), "{bad}");
    }
}
