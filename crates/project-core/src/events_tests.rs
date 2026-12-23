use super::*;
use serde_json::json;
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;

/// A fake `gh` that answers each endpoint from a file holding a whole `--include` response, answers 304 when the sent
/// ETag matches the file's, and logs every call. A missing file is a 404.
pub(crate) struct Fake {
    dir: tempfile::TempDir,
    bin: PathBuf,
    now: Cell<u64>,
    version: Cell<u32>,
}

pub(crate) const OPEN: &str =
    "repos/acme/api/pulls?state=open&sort=updated&direction=desc&per_page=50&page=1";
pub(crate) const CLOSED: &str =
    "repos/acme/api/pulls?state=closed&sort=updated&direction=desc&per_page=50&page=1";
pub(crate) const COMMITS: &str = "repos/acme/api/commits?per_page=30";

pub(crate) fn sha(n: u8) -> String {
    format!("{n:02x}").repeat(20)
}

pub(crate) fn runs_ep(n: u8) -> String {
    format!(
        "repos/acme/api/commits/{}/check-runs?per_page=100&page=1",
        sha(n)
    )
}

pub(crate) fn status_ep(n: u8) -> String {
    format!(
        "repos/acme/api/commits/{}/status?per_page=100&page=1",
        sha(n)
    )
}

fn key(ep: &str) -> String {
    ep.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

pub(crate) fn pr(number: u64, head: u8, at: &str) -> Value {
    json!({"number": number, "head": {"sha": sha(head)}, "updated_at": at, "closed_at": null, "merged_at": null,
           "merge_commit_sha": sha(99), "title": "secret title"})
}

pub(crate) fn closed(number: u64, head: u8, at: &str, merged: bool) -> Value {
    let mut v = pr(number, head, at);
    v["closed_at"] = json!(at);
    if merged {
        v["merged_at"] = json!(at);
    }
    v
}

impl Fake {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().display();
        let script = format!(
            r#"#!/bin/sh
echo "$*" >> "{d}/calls.log"
[ "$1" = api ] && [ "$2" = --method ] && [ "$3" = GET ] && [ "$4" = --include ] && [ "$5 $6" = "--hostname github.com" ] || {{ echo "bad argv" >&2; exit 2; }}
shift 6
inm=""
if [ "$1" = -H ]; then inm="${{2#If-None-Match: }}"; shift 2; fi
f="{d}/$(printf '%s' "$1" | tr -c 'A-Za-z0-9' '_')"
if [ -f "$f.sleep" ]; then exec sleep 5; fi
if [ ! -f "$f" ]; then printf 'HTTP/2.0 404 Not Found\n\r\n{{}}'; echo "gh: Not Found (HTTP 404)" >&2; exit 1; fi
if [ -n "$inm" ] && [ -f "$f.etag" ] && [ "$inm" = "$(cat "$f.etag")" ]; then
  printf 'HTTP/2.0 304 Not Modified\n\r\n'; echo "gh: HTTP 304" >&2; exit 1
fi
cat "$f"
[ -f "$f.fail" ] && exit 1
exit 0
"#
        );
        let bin = dir.path().join("gh");
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        Fake {
            dir,
            bin,
            now: Cell::new(1_000_000),
            version: Cell::new(0),
        }
    }

    fn path(&self, ep: &str, ext: &str) -> PathBuf {
        self.dir.path().join(format!("{}{ext}", key(ep)))
    }

    /// A 200 with a new ETag.
    pub(crate) fn ok(&self, ep: &str, body: Value) {
        self.ok_with(ep, &body.to_string(), "");
    }

    fn ok_with(&self, ep: &str, body: &str, headers: &str) {
        self.version.set(self.version.get() + 1);
        let etag = format!("W/\"v{}\"", self.version.get());
        fs::write(self.path(ep, ".etag"), &etag).unwrap();
        fs::write(
            self.path(ep, ""),
            format!("HTTP/2.0 200 OK\nEtag: {etag}\r\n{headers}\r\n{body}"),
        )
        .unwrap();
        let _ = fs::remove_file(self.path(ep, ".fail"));
    }

    pub(crate) fn fail(&self, ep: &str, status: &str, headers: &str, body: &str) {
        let _ = fs::remove_file(self.path(ep, ".etag"));
        fs::write(
            self.path(ep, ""),
            format!("HTTP/2.0 {status}\n{headers}\r\n{body}"),
        )
        .unwrap();
        fs::write(self.path(ep, ".fail"), "").unwrap();
    }

    /// `runs` are (status, conclusion) pairs; `statuses` is the combined state, if there is any commit status.
    pub(crate) fn checks(&self, head: u8, runs: &[(&str, &str)], status: Option<&str>) {
        let list: Vec<Value> = runs
            .iter()
            .map(|(s, c)| json!({"status": s, "conclusion": if c.is_empty() { Value::Null } else { json!(c) }}))
            .collect();
        self.ok(
            &runs_ep(head),
            json!({"total_count": list.len(), "check_runs": list}),
        );
        let n = usize::from(status.is_some());
        self.ok(
            &status_ep(head),
            json!({"state": status.unwrap_or("pending"), "total_count": n, "statuses": vec![json!({}); n]}),
        );
    }

    pub(crate) fn passed(&self, head: u8) {
        self.checks(head, &[("completed", "success")], None);
    }

    pub(crate) fn commits(&self, heads: &[u8]) {
        let list: Vec<Value> = heads.iter().map(|h| json!({"sha": sha(*h)})).collect();
        self.ok(COMMITS, Value::Array(list));
    }

    /// One open PR (#1) with running checks, one old merged PR, a green default branch.
    pub(crate) fn standard() -> Self {
        let f = Self::new();
        f.commits(&[10]);
        f.passed(10);
        f.ok(OPEN, json!([pr(1, 1, "2026-01-02T00:00:00Z")]));
        f.checks(1, &[("in_progress", "")], None);
        f.ok(CLOSED, json!([closed(0, 50, "2026-01-01T00:00:00Z", true)]));
        f
    }

    pub(crate) fn opts(&self) -> Options {
        Options {
            gh: Some(self.bin.clone()),
            timeout_secs: 5,
            ..Default::default()
        }
    }

    /// A poll one interval after the last.
    fn poll_with(&self, s: &mut FeedState, opts: &Options) -> Poll {
        self.now.set(self.now.get() + 61);
        poll("acme/api", s, self.now.get(), opts).unwrap()
    }

    fn poll(&self, s: &mut FeedState) -> Poll {
        self.poll_with(s, &self.opts())
    }

    pub(crate) fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }
}

#[test]
fn baseline_emits_nothing_and_unchanged_polls_send_the_etag_and_emit_nothing() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    let first = f.poll(&mut s);
    assert!(first.events.is_empty() && first.complete, "{first:?}");
    assert_eq!(s.branch().checks, CheckState::Passed);
    assert_eq!(s.branch().head, Some(sha(10)));
    let n = f.calls().len();
    assert!(f.calls().iter().all(|c| !c.contains("If-None-Match")));

    let again = f.poll(&mut s);
    assert!(again.events.is_empty() && again.complete, "{again:?}");
    let calls = f.calls()[n..].to_vec();
    assert_eq!(calls.len(), n);
    assert!(
        calls.iter().all(|c| c.starts_with(
            "api --method GET --include --hostname github.com -H If-None-Match: W/\"v"
        )),
        "{calls:?}"
    );
    // a 304 keeps what was known
    assert_eq!(s.branch().checks, CheckState::Passed);
}

#[test]
fn each_event_once() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);

    // checks finish on the open PR
    f.checks(
        1,
        &[("completed", "success"), ("completed", "skipped")],
        None,
    );
    let done = vec![Event::ChecksFinished {
        number: 1,
        head: sha(1),
        outcome: CheckState::Passed,
    }];
    assert_eq!(f.poll(&mut s).events, done);
    assert!(f.poll(&mut s).events.is_empty());

    // PR 1 merged, PR 2 opened, main moves and turns red while something still runs
    f.ok(OPEN, json!([pr(2, 2, "2026-02-01T00:00:00Z")]));
    f.ok(CLOSED, json!([closed(1, 1, "2026-02-01T00:00:00Z", true)]));
    f.checks(2, &[("queued", "")], None);
    f.commits(&[11, 10]);
    f.checks(11, &[("completed", "failure"), ("in_progress", "")], None);
    let r = f.poll(&mut s);
    assert_eq!(
        r.events,
        vec![
            Event::NewCommits {
                head: sha(11),
                count: 1,
                more: false
            },
            Event::BranchRed { head: sha(11) },
            Event::PrOpened {
                number: 2,
                head: sha(2)
            },
            Event::PrMerged {
                number: 1,
                head: sha(1),
                merge_commit: Some(sha(99))
            },
        ]
    );
    assert!(f.poll(&mut s).events.is_empty());

    // PR 2 closed unmerged, then bumped by a comment: still once
    f.ok(OPEN, json!([]));
    f.ok(CLOSED, json!([closed(2, 2, "2026-03-01T00:00:00Z", false)]));
    assert_eq!(
        f.poll(&mut s).events,
        vec![Event::PrClosed {
            number: 2,
            head: sha(2)
        }]
    );
    let mut bumped = closed(2, 2, "2026-03-01T00:00:00Z", false);
    bumped["updated_at"] = json!("2026-03-02T00:00:00Z");
    f.ok(CLOSED, json!([bumped]));
    assert!(f.poll(&mut s).events.is_empty());

    // main turns green again
    f.commits(&[12, 11]);
    f.checks(12, &[], Some("success"));
    let r = f.poll(&mut s);
    assert_eq!(r.events[1], Event::BranchGreen { head: sha(12) });

    // opened and merged between two polls
    f.ok(CLOSED, json!([closed(3, 3, "2026-04-01T00:00:00Z", true)]));
    assert_eq!(f.poll(&mut s).events.len(), 2);
    // no titles anywhere in the feed or its state
    assert!(!serde_json::to_string(&s).unwrap().contains("secret title"));
}

#[test]
fn a_push_or_rerun_reports_checks_again() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    f.passed(1);
    assert_eq!(f.poll(&mut s).events.len(), 1);
    // rerun
    f.checks(1, &[("in_progress", "")], None);
    assert!(f.poll(&mut s).events.is_empty());
    f.passed(1);
    assert_eq!(f.poll(&mut s).events.len(), 1);
    // push
    f.ok(OPEN, json!([pr(1, 3, "2026-02-01T00:00:00Z")]));
    f.checks(3, &[("completed", "cancelled")], None);
    assert_eq!(
        f.poll(&mut s).events,
        vec![Event::ChecksFinished {
            number: 1,
            head: sha(3),
            outcome: CheckState::Failed
        }]
    );
}

#[test]
fn finished_checks_seen_first_at_baseline_are_history() {
    let f = Fake::standard();
    f.checks(1, &[("completed", "failure")], None);
    f.checks(10, &[("completed", "failure")], None);
    let mut s = FeedState::default();
    assert!(f.poll(&mut s).events.is_empty());
    assert!(f.poll(&mut s).events.is_empty());
    assert_eq!(s.branch().checks, CheckState::Failed);
}

#[test]
fn skipped_pending_and_missing_checks_are_never_green() {
    for (runs, status, want) in [
        (vec![], None, CheckState::NoChecks),
        (
            vec![("completed", "skipped"), ("completed", "neutral")],
            None,
            CheckState::Skipped,
        ),
        (
            vec![("completed", "success"), ("queued", "")],
            None,
            CheckState::Pending,
        ),
        (
            vec![("completed", "success")],
            Some("pending"),
            CheckState::Pending,
        ),
        (
            vec![("completed", "success")],
            Some("failure"),
            CheckState::Failed,
        ),
        (
            vec![("completed", "something_new")],
            None,
            CheckState::Unknown,
        ),
        (vec![("completed", "")], None, CheckState::Unknown),
    ] {
        let f = Fake::standard();
        f.checks(10, &runs, status);
        let mut s = FeedState::default();
        f.poll(&mut s);
        assert_eq!(s.branch().checks, want, "{runs:?} {status:?}");
    }
}

#[test]
fn a_partial_read_is_unknown_and_reports_no_green() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    f.checks(10, &[("completed", "failure")], None);
    assert_eq!(
        f.poll(&mut s).events,
        vec![Event::BranchRed { head: sha(10) }]
    );

    // runs pass but statuses cannot be read
    f.passed(10);
    f.fail(&status_ep(10), "500 Server Error", "", "{}");
    let r = f.poll(&mut s);
    assert!(r.events.is_empty() && !r.complete, "{r:?}");
    assert_eq!(s.branch().checks, CheckState::Unknown);

    // more check runs than are read
    f.passed(10);
    f.ok(
        &runs_ep(10),
        json!({"total_count": 500, "check_runs": [{"status": "completed", "conclusion": "success"}]}),
    );
    let r = f.poll(&mut s);
    assert!(r.events.is_empty() && !r.complete, "{r:?}");
    assert_eq!(s.branch().checks, CheckState::Unknown);

    // the incomplete answer's ETag was not kept: the next poll asks again and still says so
    let n = f.calls().len();
    let r = f.poll(&mut s);
    assert!(!r.complete, "{r:?}");
    assert_eq!(s.branch().checks, CheckState::Unknown);
    let runs = format!("{}/check-runs", sha(10));
    assert!(f.calls()[n..]
        .iter()
        .any(|c| c.contains(&runs) && !c.contains("If-None-Match")));

    f.passed(10);
    assert_eq!(
        f.poll(&mut s).events,
        vec![Event::BranchGreen { head: sha(10) }]
    );
}

#[test]
fn a_pr_created_during_a_poll_is_reported_opened_exactly_once() {
    // in the open list, then closed before the closed list was read
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    f.ok(OPEN, json!([pr(2, 2, "2026-02-01T00:00:00Z")]));
    f.ok(CLOSED, json!([closed(2, 2, "2026-02-01T00:00:01Z", true)]));
    let events = f.poll(&mut s).events;
    assert!(
        matches!(
            events[..],
            [
                Event::PrOpened { number: 2, .. },
                Event::PrMerged { number: 2, .. }
            ]
        ),
        "{events:?}"
    );

    // #3 appears after the open list was read; #4 is created and closed before the closed list is
    f.ok(OPEN, json!([]));
    f.ok(CLOSED, json!([closed(4, 4, "2026-03-01T00:00:00Z", false)]));
    assert_eq!(f.poll(&mut s).events.len(), 2);
    f.ok(OPEN, json!([pr(3, 3, "2026-03-01T00:00:00Z")]));
    f.checks(3, &[("queued", "")], None);
    assert_eq!(
        f.poll(&mut s).events,
        vec![Event::PrOpened {
            number: 3,
            head: sha(3)
        }]
    );

    // #6 is opened and closed between polls, then reopened: not opened a second time
    f.ok(CLOSED, json!([closed(6, 6, "2026-04-01T00:00:00Z", false)]));
    assert_eq!(f.poll(&mut s).events.len(), 2);
    f.ok(OPEN, json!([pr(6, 6, "2026-05-01T00:00:00Z")]));
    f.checks(6, &[("queued", "")], None);
    assert!(f.poll(&mut s).events.is_empty());
}

#[test]
fn checks_are_not_finished_while_one_runs_or_a_source_cannot_be_read() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    let failed = vec![Event::ChecksFinished {
        number: 1,
        head: sha(1),
        outcome: CheckState::Failed,
    }];
    let running = [("completed", "failure"), ("in_progress", "")];
    let done = [("completed", "failure")];
    let unreadable = || f.fail(&status_ep(1), "500 Server Error", "", "{}");

    f.checks(1, &running, None);
    unreadable();
    assert!(f.poll(&mut s).events.is_empty());
    // all runs done, statuses still unreadable
    f.checks(1, &done, None);
    unreadable();
    assert!(f.poll(&mut s).events.is_empty());
    f.checks(1, &done, None);
    assert_eq!(f.poll(&mut s).events, failed);

    // a rerun seen while statuses are unreadable: the second failure is reported
    f.checks(1, &[("in_progress", "")], None);
    unreadable();
    assert!(f.poll(&mut s).events.is_empty());
    f.checks(1, &done, None);
    assert_eq!(f.poll(&mut s).events, failed);
}

#[test]
fn malformed_answers_change_nothing_and_the_events_come_later() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    f.ok(OPEN, json!([]));
    for bad in ["{not json", r#"{"message":"odd"}"#, r#"[{"number":1}]"#] {
        f.ok_with(CLOSED, bad, "");
        let r = f.poll(&mut s);
        assert!(r.events.is_empty() && !r.complete, "{bad}: {r:?}");
    }
    f.ok_with(COMMITS, r#"[{"sha":"../../x"}]"#, "");
    let r = f.poll(&mut s);
    assert!(!r.complete);
    assert_eq!(s.branch().checks, CheckState::Unknown);
    assert!(f.calls().iter().all(|c| !c.contains("..")));

    f.ok(CLOSED, json!([closed(1, 1, "2026-02-01T00:00:00Z", true)]));
    f.commits(&[10]);
    let r = f.poll(&mut s);
    assert_eq!(r.events.len(), 1, "{r:?}");
    assert!(r.complete);
}

#[test]
fn a_failed_first_read_is_not_a_baseline() {
    let f = Fake::standard();
    f.fail(CLOSED, "502 Bad Gateway", "", "");
    let mut s = FeedState::default();
    assert!(!f.poll(&mut s).complete);
    f.ok(CLOSED, json!([closed(7, 50, "2026-01-01T00:00:00Z", true)]));
    let r = f.poll(&mut s);
    assert!(r.events.is_empty() && r.complete, "{r:?}");
}

#[test]
fn the_minimum_interval_is_enforced() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    let opts = Options {
        interval_secs: 1,
        ..f.opts()
    };
    let r = poll("acme/api", &mut s, 100, &opts).unwrap();
    assert_eq!(r.next_poll_at, 160);
    let n = f.calls().len();
    let r = poll("acme/api", &mut s, 159, &opts).unwrap();
    assert_eq!(r.status, PollStatus::NotDue);
    assert!(!r.complete);
    assert_eq!(f.calls().len(), n);
    assert_eq!(
        poll("acme/api", &mut s, 160, &opts).unwrap().status,
        PollStatus::Polled
    );
}

#[test]
fn retry_after_and_rate_limit_headers_stop_the_poll_and_back_off() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    let n = f.calls().len();

    f.fail(
        COMMITS,
        "429 Too Many Requests",
        "Retry-After: 600\r\n",
        "{}",
    );
    let r = f.poll(&mut s);
    assert_eq!(r.status, PollStatus::RateLimited);
    assert!(r.events.is_empty() && !r.complete);
    assert_eq!(r.next_poll_at, f.now.get() + 600);
    assert_eq!(f.calls().len(), n + 1, "nothing after the refusal");
    assert_eq!(s.branch().checks, CheckState::Unknown);
    assert_eq!(f.poll(&mut s).status, PollStatus::NotDue);

    // the primary limit: no calls left until the reset time
    let reset = f.now.get() + 2000;
    let h = format!("X-Ratelimit-Remaining: 0\r\nX-Ratelimit-Reset: {reset}\r\n");
    f.fail(COMMITS, "403 Forbidden", &h, "{}");
    f.now.set(f.now.get() + 600);
    let r = f.poll(&mut s);
    assert_eq!((r.status, r.next_poll_at), (PollStatus::RateLimited, reset));

    // a secondary limit with no headers doubles with each refusal
    f.fail(
        COMMITS,
        "403 Forbidden",
        "",
        r#"{"message":"You have exceeded a secondary rate limit"}"#,
    );
    f.now.set(reset);
    let r = f.poll(&mut s);
    assert_eq!(r.next_poll_at, f.now.get() + 240);

    // a 403 without any of those signs is only a lack of access
    f.fail(COMMITS, "403 Forbidden", "", "{}");
    f.now.set(f.now.get() + 300);
    let r = f.poll(&mut s);
    assert_eq!(r.status, PollStatus::Polled);
    assert!(r.problems[0].contains("no access"), "{r:?}");
}

#[test]
fn the_last_allowed_call_is_used_and_no_more_are_made() {
    let f = Fake::standard();
    let h = "X-Ratelimit-Remaining: 0\r\nX-Ratelimit-Reset: 2000000\r\n";
    f.ok_with(COMMITS, &json!([{"sha": sha(10)}]).to_string(), h);
    let mut s = FeedState::default();
    let r = f.poll(&mut s);
    assert_eq!(r.status, PollStatus::RateLimited);
    // further off than a day is not believed
    assert_eq!(r.next_poll_at, f.now.get() + MAX_WAIT_SECS);
    assert_eq!(f.calls().len(), 1);
    assert_eq!(s.branch().head, Some(sha(10)));
}

#[test]
fn a_timeout_is_unknown_and_the_poll_goes_on() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    fs::write(f.path(&runs_ep(10), ".sleep"), "").unwrap();
    f.ok(CLOSED, json!([closed(1, 1, "2026-02-01T00:00:00Z", true)]));
    let opts = Options {
        timeout_secs: 1,
        ..f.opts()
    };
    let r = f.poll_with(&mut s, &opts);
    assert_eq!(s.branch().checks, CheckState::Unknown);
    assert!(
        r.problems.contains(&"check runs: timed out".to_string()),
        "{r:?}"
    );
    assert!(matches!(r.events[..], [Event::PrMerged { number: 1, .. }]));
}

#[test]
fn page_item_and_size_caps() {
    let f = Fake::standard();
    f.ok_with(
        OPEN,
        &json!([
            pr(1, 1, "2026-01-02T00:00:00Z"),
            pr(2, 2, "2026-01-03T00:00:00Z")
        ])
        .to_string(),
        "Link: <https://api.github.com/x?page=2>; rel=\"next\"\r\n",
    );
    f.checks(2, &[("queued", "")], None);
    let opts = Options {
        max_pages: 1,
        max_checked_prs: 1,
        ..f.opts()
    };
    let mut s = FeedState::default();
    let r = f.poll_with(&mut s, &opts);
    assert!(!r.complete);
    assert_eq!(r.problems.len(), 2, "{r:?}");
    let calls = f.calls();
    assert!(calls.iter().all(|c| !c.ends_with("&page=2")));
    // only the most recently updated PR has its checks read
    assert!(calls.iter().all(|c| !c.contains(&format!("{}/", sha(1)))));

    // an unchanged list that did not fit is still reported
    let r = f.poll_with(&mut s, &opts);
    assert!(
        r.problems
            .contains(&"open pull requests: more than the page limit".to_string()),
        "{r:?}"
    );

    let small = Options {
        max_response_bytes: 40,
        ..f.opts()
    };
    let r = f.poll_with(&mut FeedState::default(), &small);
    assert!(
        r.problems
            .contains(&"default branch: response over the size limit".to_string()),
        "{r:?}"
    );
}

#[test]
fn state_survives_serialising_and_resets_for_another_repository() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    let mut back: FeedState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    // the current colour is not saved: unknown until read again
    assert_eq!(back.branch().checks, CheckState::Unknown);
    f.ok(CLOSED, json!([closed(1, 1, "2026-02-01T00:00:00Z", true)]));
    assert_eq!(f.poll(&mut back).events.len(), 1);
    assert_eq!(back.branch().checks, CheckState::Passed);

    let r = poll("acme/other", &mut back, 1, &f.opts()).unwrap();
    assert!(r.events.is_empty());
    assert_eq!(back.repo, "acme/other");
    assert!(back.pulls.open.is_empty());
}

#[test]
fn a_bad_name_or_saved_etag_never_reaches_gh() {
    let f = Fake::standard();
    for bad in [
        "",
        "acme",
        "acme/..",
        "-x/api",
        "acme/a?b",
        "acme/a;ls",
        "a/b/c",
    ] {
        assert!(
            poll(bad, &mut FeedState::default(), 1, &f.opts()).is_err(),
            "{bad}"
        );
    }
    assert!(f.calls().is_empty());
    let mut s = FeedState::default();
    f.poll(&mut s);
    s.branch.etag = Some("x\r\nAuthorization: y".into());
    f.poll(&mut s);
    assert!(f.calls().iter().all(|c| !c.contains("Authorization")));
    // no gh at all
    let none = Options {
        gh: Some(PathBuf::from("/nonexistent/gh")),
        ..f.opts()
    };
    let r = f.poll_with(&mut s, &none);
    assert!(!r.complete && r.events.is_empty());
    assert_eq!(s.branch().checks, CheckState::Unknown);
}

fn into_main(mut row: Value) -> Value {
    row["base"] = json!({"ref": "main", "repo": {"default_branch": "main"}});
    row
}

#[test]
fn each_open_pull_request_has_its_checks_and_a_failure_to_read_them_is_unknown() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    assert!(s.pulls().is_empty());
    f.poll(&mut s);
    assert_eq!(s.pulls(), vec![(1, sha(1), CheckState::Pending)]);
    f.passed(1);
    f.poll(&mut s);
    assert_eq!(s.pulls()[0].2, CheckState::Passed);
    // unchanged answers keep it
    f.poll(&mut s);
    assert_eq!(s.pulls()[0].2, CheckState::Passed);

    f.fail(&runs_ep(1), "500 Error", "", "{}");
    f.poll(&mut s);
    assert_eq!(s.pulls()[0].2, CheckState::Unknown);
    f.passed(1);
    f.poll(&mut s);
    assert_eq!(s.pulls()[0].2, CheckState::Passed);
    f.fail(CLOSED, "500 Error", "", "{}");
    f.poll(&mut s);
    assert_eq!(s.pulls(), vec![(1, sha(1), CheckState::Unknown)]);
}

#[test]
fn a_pull_request_past_the_limit_is_unknown() {
    let f = Fake::standard();
    f.ok(
        OPEN,
        json!([
            pr(2, 2, "2026-01-03T00:00:00Z"),
            pr(1, 1, "2026-01-02T00:00:00Z")
        ]),
    );
    f.passed(1);
    f.passed(2);
    let mut s = FeedState::default();
    let one = Options {
        max_checked_prs: 1,
        ..f.opts()
    };
    f.poll_with(&mut s, &one);
    let states: Vec<CheckState> = s.pulls().iter().map(|p| p.2).collect();
    assert_eq!(states, [CheckState::Unknown, CheckState::Passed]);
}

#[test]
fn a_merge_is_kept_until_the_default_branch_is_green_with_it() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    f.ok(OPEN, json!([]));
    f.ok(
        CLOSED,
        json!([into_main(closed(1, 1, "2026-01-04T00:00:00Z", true))]),
    );
    let numbers = |s: &FeedState| s.merged().iter().map(|m| m.number).collect::<Vec<_>>();
    f.poll(&mut s);
    assert_eq!(numbers(&s), [1]);
    assert_eq!(s.merged()[0].merge_commit, sha(99));

    f.commits(&[99, 10]);
    f.checks(99, &[("in_progress", "")], None);
    f.poll(&mut s);
    assert_eq!(numbers(&s), [1], "still running");
    f.checks(99, &[("completed", "failure")], None);
    f.poll(&mut s);
    assert_eq!(numbers(&s), [1], "red");
    f.fail(&runs_ep(99), "500 Error", "", "{}");
    f.poll(&mut s);
    assert_eq!(numbers(&s), [1], "not known");
    // it survives a restart, and a later commit that includes it is enough
    let mut s: FeedState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    f.commits(&[98, 99, 10]);
    f.passed(98);
    f.poll(&mut s);
    assert!(numbers(&s).is_empty());
}

#[test]
fn a_merge_elsewhere_is_not_kept_and_one_the_branch_does_not_have_is_let_go() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    let mut other = into_main(closed(2, 2, "2026-01-04T00:00:00Z", true));
    other["base"]["ref"] = json!("release");
    f.ok(
        CLOSED,
        json!([other, into_main(closed(1, 1, "2026-01-04T00:00:00Z", true))]),
    );
    f.poll(&mut s);
    assert_eq!(s.merged().len(), 1);
    f.poll(&mut s);
    assert_eq!(s.merged().len(), 1, "the list may lag");
    f.poll(&mut s);
    assert!(s.merged().is_empty());
}

#[test]
fn a_poll_stops_before_its_next_call_and_leaves_a_share_of_the_limit() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    let left = Cell::new(2);
    let go = || {
        left.set(left.get() - 1);
        left.get() >= 0
    };
    let p = poll_while("acme/api", &mut s, 1_000_000, &f.opts(), &go).unwrap();
    assert_eq!(f.calls().len(), 2);
    assert!(!p.complete);
    assert_eq!(s.branch().checks, CheckState::Unknown);

    let f = Fake::standard();
    let mut s = FeedState::default();
    let sparing = Options {
        keep_free_percent: 20,
        ..f.opts()
    };
    let headers = |left: u32| {
        let list = json!([{"sha": sha(10)}]).to_string();
        let limit = format!(
            "X-Ratelimit-Limit: 5000\r\nX-Ratelimit-Remaining: {left}\r\nX-Ratelimit-Reset: 1002000\r\n"
        );
        f.ok_with(COMMITS, &list, &limit);
    };
    headers(1001);
    assert_eq!(f.poll_with(&mut s, &sparing).status, PollStatus::Polled);
    headers(999);
    let p = f.poll_with(&mut s, &sparing);
    assert_eq!(
        (p.status, p.next_poll_at),
        (PollStatus::RateLimited, 1_002_000)
    );
    // what was begun is finished
    assert!(p.complete);
    assert_eq!(s.pulls()[0].2, CheckState::Pending);
    // the runner does not hold back
    let mut s = FeedState::default();
    assert_eq!(f.poll(&mut s).status, PollStatus::Polled);
}

#[test]
fn every_merge_that_a_red_branch_has_is_kept() {
    let f = Fake::standard();
    let mut s = FeedState::default();
    f.poll(&mut s);
    let rows: Vec<Value> = (1..=25)
        .rev()
        .map(|n| {
            let at = format!("2026-01-04T00:00:{n:02}Z");
            let mut row = into_main(closed(n, n as u8, &at, true));
            row["merge_commit_sha"] = json!(sha(100 + n as u8));
            row
        })
        .collect();
    f.ok(OPEN, json!([]));
    f.ok(CLOSED, json!(rows));
    f.poll(&mut s);
    f.commits(&(101..=125).rev().collect::<Vec<u8>>());
    f.checks(125, &[("completed", "failure")], None);
    f.poll(&mut s);
    f.poll(&mut s);
    assert_eq!(s.merged().len(), 25);
}
