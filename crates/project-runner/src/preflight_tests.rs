use super::*;
use crate::credentials::FakeStore;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const FAKE: &str = "test_token_0000000000000000";

/// Answers by endpoint without its query; anything not set is a 404.
#[derive(Clone, Default)]
struct FakeHub {
    replies: HashMap<String, Reply>,
    asked: Rc<RefCell<Vec<String>>>,
}

impl FakeHub {
    fn set(&mut self, endpoint: &str, body: &str) {
        self.replies
            .insert(endpoint.to_string(), Reply::Ok(body.to_string()));
    }
    fn fail(&mut self, endpoint: &str) {
        self.replies.insert(endpoint.to_string(), Reply::Unreadable);
    }
}

impl GitHub for FakeHub {
    fn get(&self, endpoint: &str) -> Reply {
        self.asked.borrow_mut().push(endpoint.to_string());
        let path = endpoint.split('?').next().unwrap();
        let exact = self.replies.get(endpoint);
        let reply = exact.or_else(|| self.replies.get(path));
        reply.cloned().unwrap_or(Reply::NotFound)
    }
    fn raw(&self, endpoint: &str) -> Reply {
        self.get(endpoint)
    }
}

const CI: &str = "on: pull_request\npermissions:\n  contents: read\njobs:\n  test:\n    runs-on: ubuntu-latest\n";
const RULES: &str = r#"[
  {"type":"deletion","ruleset_id":7},
  {"type":"pull_request","ruleset_id":7,"parameters":{"require_code_owner_review":true}},
  {"type":"required_status_checks","ruleset_id":7,
   "parameters":{"required_status_checks":[{"context":"test","integration_id":15368}]}}
]"#;

/// A check run from GitHub Actions.
fn ran(name: &str, conclusion: &str) -> String {
    format!(r#"{{"name":"{name}","conclusion":{conclusion},"app":{{"id":15368}}}}"#)
}

fn check_runs(runs: &[String]) -> String {
    format!(r#"{{"check_runs":[{}]}}"#, runs.join(","))
}

/// A repository that passes, with a confirmed review path.
fn good() -> FakeHub {
    let mut h = FakeHub::default();
    h.set(
        "repos/o/a",
        r#"{"full_name":"O/A","default_branch":"main","permissions":{"admin":false}}"#,
    );
    h.set("repos/o/a/rules/branches/main", RULES);
    h.set("repos/o/a/branches/main", r#"{"protected":true}"#);
    h.set("repos/o/a/rulesets/7", r#"{"bypass_actors":[]}"#);
    h.set(
        "repos/o/a/commits/main/check-runs",
        &check_runs(&[ran("test", r#""success""#)]),
    );
    h.set("repos/o/a/commits/main/status", r#"{"statuses":[]}"#);
    h.set(
        "repos/o/a/contents/.github/workflows",
        r#"[{"name":"ci.yml","type":"file"},{"name":"notes.txt","type":"file"}]"#,
    );
    h.set("repos/o/a/contents/.github/workflows/ci.yml", CI);
    h.set("repos/o/a/contents/.github/CODEOWNERS", "# c\n* @o\n");
    h
}

fn enabled(acknowledged: &str) -> Enabled {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        settings::settings_file(d.path()),
        format!(
            r#"{{"enabled":true,"repositories":["o/a"],"acknowledged":{{"o/a":[{acknowledged}]}}}}"#
        ),
    )
    .unwrap();
    settings::load(d.path()).unwrap()
}

fn stored() -> FakeStore {
    let s = FakeStore::default();
    s.set(&Token::parse(FAKE).unwrap()).unwrap();
    s
}

fn run_with(hub: &FakeHub, on: &Enabled) -> Result<Clearance, Refusal> {
    check(on, "o/a", &stored(), |_| Some(hub.clone()))
}

fn run(hub: &FakeHub) -> Result<Clearance, Refusal> {
    run_with(hub, &enabled(""))
}

#[test]
fn a_protected_repository_with_clean_workflows_passes() {
    let c = run(&good()).unwrap();
    assert_eq!(c.repository(), "o/a");
    assert_eq!(c.default_branch(), "main");
    assert_eq!(c.required_checks(), ["test"]);
    assert_eq!(c.review_gaps(), []);
}

#[test]
fn only_listed_repositories_and_only_with_a_token() {
    let on = enabled("");
    let never = |_: Token| -> Option<FakeHub> { panic!("must not connect") };
    for name in ["o/other", "o/a/b", "nope"] {
        assert_eq!(check(&on, name, &stored(), never), Err(Refusal::NotEnabled));
    }
    assert_eq!(
        check(&on, "o/a", &FakeStore::default(), never),
        Err(Refusal::NoCredential)
    );
    let broken = FakeStore {
        broken: true,
        ..Default::default()
    };
    assert_eq!(
        check(&on, "o/a", &broken, never),
        Err(Refusal::Credential(StoreError::Unavailable))
    );
    assert_eq!(
        check(&on, "o/a", &stored(), |_| None::<FakeHub>),
        Err(Refusal::NoGh)
    );
    let mut renamed = good();
    renamed.set(
        "repos/o/a",
        r#"{"full_name":"o/b","default_branch":"main"}"#,
    );
    assert_eq!(run(&renamed), Err(Refusal::NotEnabled));
}

#[test]
fn anything_unreadable_means_not_protected() {
    for endpoint in [
        "repos/o/a",
        "repos/o/a/rules/branches/main",
        "repos/o/a/branches/main",
        "repos/o/a/contents/.github/workflows",
        "repos/o/a/contents/.github/workflows/ci.yml",
    ] {
        let mut h = good();
        h.fail(endpoint);
        assert!(
            matches!(run(&h), Err(Refusal::Unreadable(_) | Refusal::Workflow(_))),
            "{endpoint}"
        );
        // A missing answer is no better, the workflow folder included.
        h.replies.remove(endpoint);
        assert!(run(&h).is_err(), "{endpoint}");
    }
    for (endpoint, body) in [
        ("repos/o/a/rules/branches/main", "{}"),
        ("repos/o/a/rules/branches/main", "[{}]"),
        ("repos/o/a/branches/main", "{}"),
        ("repos/o/a", r#"{"full_name":"o/a","default_branch":"a?b"}"#),
    ] {
        let mut h = good();
        h.set(endpoint, body);
        assert!(matches!(run(&h), Err(Refusal::Unreadable(_))), "{body}");
    }
}

#[test]
fn a_branch_needs_required_checks() {
    let mut h = good();
    h.set("repos/o/a/rules/branches/main", "[]");
    h.set("repos/o/a/branches/main", r#"{"protected":false}"#);
    assert_eq!(run(&h), Err(Refusal::NotProtected));
    h.set("repos/o/a/branches/main", r#"{"protected":true}"#);
    assert_eq!(run(&h), Err(Refusal::NoRequiredChecks));
    let classic = |level: &str| {
        format!(
            r#"{{"protected":true,"protection":{{"enabled":true,"required_status_checks":
            {{"enforcement_level":"{level}","contexts":["test"],
              "checks":[{{"context":"test","app_id":null}}]}}}}}}"#
        )
    };
    h.set("repos/o/a/branches/main", &classic("off"));
    assert_eq!(run(&h), Err(Refusal::NoRequiredChecks));
    h.set("repos/o/a/branches/main", &classic("non_admins"));
    let c = run(&h).unwrap();
    assert_eq!(c.required_checks(), ["test"]);
    assert_eq!(
        c.review_gaps(),
        [
            ReviewGap::NoCodeOwnerReview,
            ReviewGap::UnboundCheck("test".into())
        ]
    );
}

const RUNS: &str = "repos/o/a/commits/main/check-runs";
const STATUS: &str = "repos/o/a/commits/main/status";

/// A repository whose required check `test` is bound to no app.
fn unbound() -> FakeHub {
    let mut h = good();
    h.set(
        "repos/o/a/rules/branches/main",
        &RULES.replace(r#","integration_id":15368"#, ""),
    );
    h
}

#[test]
fn a_required_check_must_run_on_the_default_branch() {
    let mut h = good();
    h.set(RUNS, &check_runs(&[ran("other", r#""success""#)]));
    assert_eq!(run(&h), Err(Refusal::NoCheckOnDefaultBranch));
    for conclusion in [r#""skipped""#, r#""cancelled""#, "null"] {
        h.set(RUNS, &check_runs(&[ran("test", conclusion)]));
        assert_eq!(
            run(&h),
            Err(Refusal::NoCheckOnDefaultBranch),
            "{conclusion}"
        );
    }
    for conclusion in [r#""failure""#, r#""neutral""#, r#""timed_out""#] {
        h.set(RUNS, &check_runs(&[ran("test", conclusion)]));
        assert!(run(&h).is_ok(), "{conclusion}");
    }
    // Another app's check of the same name is not the required one.
    let other = ran("test", r#""success""#).replace("15368", "1");
    h.set(RUNS, &check_runs(&[other]));
    assert_eq!(run(&h), Err(Refusal::NoCheckOnDefaultBranch));
}

#[test]
fn a_status_stands_only_for_a_check_bound_to_no_app() {
    let status =
        |state: &str| format!(r#"{{"statuses":[{{"context":"test","state":"{state}"}}]}}"#);
    let mut h = unbound();
    h.set(RUNS, &check_runs(&[]));
    h.set(STATUS, &status("pending"));
    assert_eq!(run(&h), Err(Refusal::NoCheckOnDefaultBranch));
    h.set(STATUS, &status("success"));
    assert!(run(&h).is_ok());
    let mut h = good();
    h.set(RUNS, &check_runs(&[]));
    h.set(STATUS, &status("success"));
    assert_eq!(run(&h), Err(Refusal::NoCheckOnDefaultBranch));
}

#[test]
fn an_unread_source_of_checks_is_said_to_be_unread() {
    for (broken, other) in [(RUNS, STATUS), (STATUS, RUNS)] {
        let mut h = good();
        h.set(RUNS, &check_runs(&[]));
        h.fail(broken);
        assert!(matches!(run(&h), Err(Refusal::Unreadable(_))), "{broken}");
        h.fail(other);
        assert!(matches!(run(&h), Err(Refusal::Unreadable(_))), "{broken}");
    }
    // A status that cannot be read does not matter once a check run is found.
    let mut h = good();
    h.fail(STATUS);
    assert!(run(&h).is_ok());
}

#[test]
fn a_required_check_is_found_on_a_later_page() {
    let mut h = good();
    let full = check_runs(&vec![ran("other", r#""success""#); PAGE]);
    h.set(&format!("{RUNS}?per_page=100&page=1"), &full);
    h.set(
        &format!("{RUNS}?per_page=100&page=2"),
        &check_runs(&[ran("test", r#""success""#)]),
    );
    assert!(run(&h).is_ok());
    // Without end, it stops.
    let mut h = good();
    h.set(RUNS, &full);
    assert_eq!(run(&h), Err(Refusal::NoCheckOnDefaultBranch));
    assert_eq!(
        h.asked
            .borrow()
            .iter()
            .filter(|e| e.starts_with(RUNS))
            .count(),
        MAX_PAGES
    );
}

#[test]
fn a_workflow_that_cannot_be_read_is_named() {
    let mut h = good();
    h.set("repos/o/a/contents/.github/workflows/ci.yml", "not yaml: [");
    let refusal = run(&h).unwrap_err();
    assert_eq!(refusal, Refusal::Workflow("ci.yml".into()));
    assert!(refusal.to_string().contains("`ci.yml`"));
    h.set(
        "repos/o/a/contents/.github/workflows",
        "[{\"name\":\"a\\u001b.yml\",\"type\":\"file\"}]",
    );
    assert_eq!(run(&h), Err(Refusal::Workflow("a?.yml".into())));
}

#[test]
fn a_folder_listing_that_may_be_cut_short_is_refused() {
    let mut h = good();
    let entry = r#"{"name":"n.txt","type":"file"}"#;
    h.set(
        "repos/o/a/contents/.github/workflows",
        &format!("[{}]", vec![entry; MAX_LISTED].join(",")),
    );
    assert!(matches!(run(&h), Err(Refusal::Unreadable(_))));
}

#[test]
fn names_with_spaces_are_read_gated_and_acknowledged() {
    let long = "j".repeat(150);
    let mut h = good();
    h.set(
        "repos/o/a/contents/.github/workflows",
        r#"[{"name":"my ci.yml","type":"file"}]"#,
    );
    h.set(
        "repos/o/a/contents/.github/workflows/my%20ci.yml",
        &format!(
            "on: push\npermissions: {{}}\njobs:\n  {long}:\n    runs-on: self-hosted\n    environment: Prod {{east}}/1\n"
        ),
    );
    let job = format!("my ci.yml:{long}");
    let Err(Refusal::Exposed(jobs)) = run(&h) else {
        panic!("not refused");
    };
    assert_eq!(jobs[0].job, job);
    assert!(run_with(&h, &enabled(&format!("\"{job}\""))).is_ok());
    h.set(
        "repos/o/a/environments/Prod%20%7Beast%7D%2F1",
        r#"{"protection_rules":[{"type":"required_reviewers","reviewers":[{"type":"User"}]}]}"#,
    );
    assert!(run(&h).is_ok());
}

#[test]
fn an_environment_named_by_an_expression_gates_nothing() {
    let mut h = good();
    h.set(
        "repos/o/a/contents/.github/workflows/ci.yml",
        &format!(
            "{CI}    environment: ${{{{ inputs.e }}}}\n    env:\n      K: ${{{{ secrets.K }}}}\n"
        ),
    );
    assert!(matches!(run(&h), Err(Refusal::Exposed(_))));
    assert!(!h.asked.borrow().iter().any(|e| e.contains("environments")));
}

#[test]
fn exposed_jobs_are_refused_until_acknowledged_or_gated() {
    let mut h = good();
    h.set(
        "repos/o/a/contents/.github/workflows/ci.yml",
        &format!("{CI}    environment: prod\n    env:\n      K: ${{{{ secrets.K }}}}\n"),
    );
    let refused = Err(Refusal::Exposed(vec![Exposure {
        job: "ci.yml:test".into(),
        why: vec![Why::Secret],
    }]));
    assert_eq!(run(&h), refused);
    assert!(run_with(&h, &enabled(r#""ci.yml:test""#)).is_ok());
    assert_eq!(run_with(&h, &enabled(r#""ci.yml:other""#)), refused);
    // An environment without reviewers gates nothing.
    h.set("repos/o/a/environments/prod", r#"{"protection_rules":[]}"#);
    assert_eq!(run(&h), refused);
    h.set(
        "repos/o/a/environments/prod",
        r#"{"protection_rules":[{"type":"required_reviewers","reviewers":[{"type":"User"}]}]}"#,
    );
    assert!(run(&h).is_ok());
}

#[test]
fn unstated_permissions_depend_on_the_default() {
    let mut h = good();
    h.set(
        "repos/o/a/contents/.github/workflows/ci.yml",
        "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n",
    );
    assert!(matches!(run(&h), Err(Refusal::Exposed(_))));
    h.set(
        "repos/o/a/actions/permissions/workflow",
        r#"{"default_workflow_permissions":"read"}"#,
    );
    assert!(run(&h).is_ok());
}

#[test]
fn a_repository_without_workflows_passes_when_its_files_can_be_listed() {
    let mut h = good();
    h.replies.remove("repos/o/a/contents/.github/workflows");
    h.set("repos/o/a/contents", "[]");
    assert!(run(&h).is_ok());
}

#[test]
fn review_path_gaps_do_not_refuse_the_job() {
    let gaps = |h: &FakeHub| run(h).unwrap().review_gaps().to_vec();
    let mut h = good();
    h.set("repos/o/a/rulesets/7", r#"{"id":7}"#);
    assert_eq!(gaps(&h), [ReviewGap::BypassUnknown]);

    let mut h = good();
    h.set(
        "repos/o/a/rulesets/7",
        r#"{"bypass_actors":[{"actor_id":5,"actor_type":"RepositoryRole"}]}"#,
    );
    assert_eq!(gaps(&h), []);
    for info in [
        r#"{"full_name":"o/a","default_branch":"main","permissions":{"admin":true}}"#,
        r#"{"full_name":"o/a","default_branch":"main"}"#,
    ] {
        h.set("repos/o/a", info);
        assert_eq!(gaps(&h), [ReviewGap::IdentityIsAdmin, ReviewGap::Bypass]);
    }

    let mut h = good();
    h.set(
        "repos/o/a/rulesets/7",
        r#"{"bypass_actors":[{"actor_id":1,"actor_type":"Integration"}]}"#,
    );
    assert_eq!(gaps(&h), [ReviewGap::Bypass]);

    let mut h = good();
    h.replies.remove("repos/o/a/contents/.github/CODEOWNERS");
    assert_eq!(gaps(&h).len(), REVIEW_PATHS.len());
    h.set("repos/o/a/contents/CODEOWNERS", "* @o\n");
    assert_eq!(gaps(&h), []);
    h.fail("repos/o/a/contents/.github/CODEOWNERS");
    assert_eq!(gaps(&h), [ReviewGap::CodeOwnersUnreadable]);
}

#[test]
fn code_owners_coverage() {
    assert!(covers("/.github/ @o", ".github/"));
    assert!(covers("AGENTS.md @o # why", "AGENTS.md"));
    assert!(!covers("/.github/workflows/ @o", ".github/"));
    assert!(!covers("* @o\n/.github/dependabot.yml\n", ".github/"));
    assert!(!covers("", ".github/"));
}

#[test]
fn the_token_is_in_no_request_or_refusal() {
    let mut h = good();
    h.fail("repos/o/a/branches/main");
    let refusal = run(&h).unwrap_err();
    assert!(!format!("{refusal} {refusal:?}").contains(FAKE));
    assert!(h.asked.borrow().iter().all(|e| !e.contains(FAKE)));
}
