use super::*;
use crate::events::tests::{closed, pr, runs_ep, sha, Fake, CLOSED, OPEN};
use serde_json::json;

const REPO: Option<&str> = Some("acme/api");

fn facts() -> GithubFacts {
    GithubFacts {
        gh: "ok".into(),
        repo: Some("acme/api".into()),
        issues: Some(vec![]),
        ..Default::default()
    }
}

fn question<'a>(data_dir: Option<&'a Path>, feed: Option<FeedState>) -> Ask<'a> {
    Ask {
        root: Path::new("/nowhere"),
        feed,
        data_dir,
        now: 1_000_000,
        go: &|| true,
    }
}

#[test]
fn a_look_has_the_branch_and_each_pull_request() {
    let f = Fake::standard();
    let a = checks(question(None, None), REPO, &f.opts());
    let look = a.look.unwrap();
    assert_eq!(look.branch, CheckState::Passed);
    assert_eq!(look.branch_head, Some(sha(10)));
    assert_eq!(
        look.pulls,
        [PullChecks {
            number: 1,
            head: sha(1),
            checks: CheckState::Pending
        }]
    );
    assert!(look.merged.is_empty() && !look.settling());
    // asked again at once, as when the owner presses Refresh
    let again = checks(question(None, a.feed), REPO, &f.opts());
    assert_eq!(again.look.unwrap().branch, CheckState::Passed);
}

#[test]
fn nothing_is_asked_about_a_project_that_is_not_on_github() {
    let f = Fake::standard();
    assert!(checks(question(None, None), None, &f.opts()).look.is_none());
    assert!(f.calls().is_empty());

    let t = tempfile::tempdir().unwrap();
    crate::git::run(t.path(), &["init", "-q"]).unwrap();
    crate::git::run(t.path(), &["remote", "add", "origin", "x"]).unwrap();
    let repo = |url: &str| {
        crate::git::run(t.path(), &["remote", "set-url", "origin", url]).unwrap();
        origin_repo(t.path())
    };
    assert_eq!(repo("https://github.com/acme/api.git").as_deref(), REPO);
    assert_eq!(repo("git@github.com:acme/api.git").as_deref(), REPO);
    assert_eq!(repo("https://corp-github.com/acme/api.git"), None);
    assert_eq!(repo("/srv/mirror/github.com/acme/api.git"), None);
}

#[test]
fn little_left_of_the_other_limit_is_a_wait_too() {
    let f = Fake::standard();
    let left = |n: u32| {
        let graphql = json!({"limit": 5000, "remaining": n, "reset": 1_002_000});
        f.ok("rate_limit", json!({"resources": {"graphql": graphql}}));
        let a = checks(question(None, None), REPO, &f.opts());
        assert_eq!(a.look.unwrap().branch, CheckState::Passed);
        a.wait_until
    };
    assert_eq!(left(1000), None);
    assert_eq!(left(999), Some(1_002_000));
}

#[test]
fn a_question_that_fails_is_told_apart_from_a_limit_of_this_app() {
    let f = Fake::standard();
    let whole = checks(question(None, None), REPO, &f.opts());
    assert!(!whole.failed && whole.look.unwrap().whole);
    let few = Options {
        max_checked_prs: 0,
        ..f.opts()
    };
    let cut = checks(question(None, None), REPO, &few);
    assert!(!cut.failed && !cut.look.unwrap().whole);
    f.fail(&runs_ep(1), "404 Not Found", "", "{}");
    let part = checks(question(None, None), REPO, &f.opts());
    assert!(part.failed && !part.look.unwrap().whole);
}

#[test]
fn facts_that_were_refused_or_are_of_another_repository_count() {
    let f = Fake::standard();
    let with = |facts: GithubFacts| {
        let mut a = checks(question(None, None), REPO, &f.opts());
        a.facts = facts;
        settle(&mut a, REPO, 1_000_000);
        a
    };
    let a = with(facts());
    assert!(a.look.is_some() && a.wait_until.is_none());
    let refused = with(GithubFacts {
        gh: "error: API rate limit exceeded".into(),
        ..facts()
    });
    assert_eq!(refused.wait_until, Some(1_000_600));
    let moved = with(GithubFacts {
        repo: Some("acme/other".into()),
        ..facts()
    });
    assert!(moved.look.is_none());
}

#[test]
fn a_refusal_says_until_when() {
    let f = Fake::standard();
    f.fail(OPEN, "429 Too Many Requests", "Retry-After: 900\r\n", "{}");
    let a = checks(question(None, None), REPO, &f.opts());
    assert_eq!(a.wait_until, Some(1_000_900));
    let look = a.look.unwrap();
    assert!(look.pulls.is_empty() && !look.whole);
}

#[test]
fn a_merge_made_while_the_app_was_closed_is_noticed_and_no_text_is_saved() {
    let f = Fake::standard();
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    checks(question(Some(&data), None), REPO, &f.opts());
    let path = file(&data, "acme/api");
    let first = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&first).contains("secret"));

    // nothing new: the saved tags are sent, and nothing is written
    let n = f.calls().len();
    fs::remove_file(&path).unwrap();
    fs::write(&path, &first).unwrap();
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    checks(question(Some(&data), None), REPO, &f.opts());
    assert!(f.calls()[n..]
        .iter()
        .all(|c| c.contains("If-None-Match") || c.ends_with(" rate_limit")));
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);

    let mut row = closed(1, 1, "2026-01-04T00:00:00Z", true);
    row["base"] = json!({"ref": "main", "repo": {"default_branch": "main"}});
    f.ok(OPEN, json!([]));
    f.ok(CLOSED, json!([row]));
    let look = checks(question(Some(&data), None), REPO, &f.opts())
        .look
        .unwrap();
    assert_eq!(look.merged[0].number, 1);
    assert!(look.settling());
}

#[test]
fn a_damaged_or_foreign_file_reads_as_nothing_and_a_link_is_not_followed() {
    let f = Fake::standard();
    let t = tempfile::tempdir().unwrap();
    let data = t.path().join("data");
    checks(question(Some(&data), None), REPO, &f.opts());
    let path = file(&data, "acme/api");
    assert_eq!(load(&data, "ACME/api").repo(), "acme/api");
    fs::copy(&path, file(&data, "acme/other")).unwrap();
    assert_eq!(load(&data, "acme/other").repo(), "");
    fs::write(&path, "{").unwrap();
    assert_eq!(load(&data, "acme/api").repo(), "");

    let target = t.path().join("target");
    fs::write(&target, "mine").unwrap();
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    checks(question(Some(&data), None), REPO, &f.opts());
    assert_eq!(fs::read_to_string(&target).unwrap(), "mine");
}

#[test]
fn what_could_not_be_read_is_unknown_in_the_next_look() {
    let f = Fake::standard();
    f.ok(OPEN, json!([pr(1, 1, "2026-01-02T00:00:00Z")]));
    f.passed(1);
    let a = checks(question(None, None), REPO, &f.opts());
    assert_eq!(a.look.unwrap().pulls[0].checks, CheckState::Passed);
    f.fail(&runs_ep(1), "502 Bad Gateway", "", "{}");
    let b = checks(question(None, a.feed), REPO, &f.opts());
    assert_eq!(b.look.unwrap().pulls[0].checks, CheckState::Unknown);
}
