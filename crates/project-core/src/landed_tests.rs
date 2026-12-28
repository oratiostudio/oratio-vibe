use super::*;
use crate::agents::Agent;
use serde_json::json;
use std::process::Command;

const SLUG: &str = "example/repo";

fn oid(n: u32) -> String {
    format!("{n:040x}")
}

fn actor_json(login: &str, typename: &str) -> Value {
    json!({ "__typename": typename, "login": login })
}

/// A merged pull request into `main` whose merge made commit `merge`, with passing checks and no review.
fn pull(number: u32, merge: u32) -> Value {
    let head = oid(1000 + number);
    json!({
        "number": number, "title": format!("Change {number}"), "body": "", "merged": true,
        "mergedAt": "2026-01-02T00:00:00Z", "baseRefName": "main", "headRefName": "work", "headRefOid": head,
        "baseRepository": { "nameWithOwner": SLUG }, "mergeCommit": { "oid": oid(merge) },
        "author": actor_json("owner", "User"), "mergedBy": { "login": "owner" },
        "tip": { "nodes": [{ "commit": { "oid": head, "statusCheckRollup": { "state": "SUCCESS" } } }] },
        "recent": { "totalCount": 1, "nodes": [] },
        "reviews": { "totalCount": 0, "nodes": [] },
    })
}

/// A commit `n` on top of `parent` that landed through `pulls`.
fn commit(n: u32, parent: Option<u32>, pulls: Vec<Value>) -> Value {
    let parents: Vec<Value> = parent.iter().map(|p| json!({ "oid": oid(*p) })).collect();
    json!({
        "oid": oid(n), "messageHeadline": format!("commit {n}"), "message": format!("commit {n}"),
        "committedDate": format!("2026-01-01T00:{:02}:00Z", n % 60),
        "parents": { "nodes": parents },
        "author": { "email": "a@example.invalid", "user": { "login": "owner" } },
        "committer": { "email": "a@example.invalid" },
        "statusCheckRollup": { "state": "SUCCESS" },
        "associatedPullRequests": { "totalCount": pulls.len(), "nodes": pulls },
    })
}

fn answer(head: u32, commits: Vec<Value>) -> Value {
    json!({ "data": { "repository": {
        "visibility": "PUBLIC", "defaultBranchRef": { "name": "main" },
        "object": { "oid": oid(head), "history": { "nodes": commits } },
    } } })
}

fn built(body: &Value) -> Landed {
    let mut l = assemble(body, SLUG, &[]);
    l.rows.iter_mut().for_each(flag_attention);
    l
}

/// The one row of a history that is one commit with one change to it.
fn one(edit: impl FnOnce(&mut Value)) -> Row {
    let mut c = commit(2, Some(1), vec![pull(7, 2)]);
    edit(&mut c);
    built(&answer(2, vec![c])).rows.remove(0)
}

fn pr(c: &mut Value) -> &mut Value {
    &mut c["associatedPullRequests"]["nodes"][0]
}

#[test]
fn squash_merge_commit_and_direct_commits_are_one_row_each_newest_first() {
    // 1 root, 2 a squash merge, 3 a direct commit, 5 a merge commit of branch commit 4
    let mut merge = commit(5, Some(3), vec![pull(8, 5)]);
    merge["parents"]["nodes"] = json!([{ "oid": oid(3) }, { "oid": oid(4) }]);
    let l = built(&answer(
        5,
        vec![
            merge,
            commit(4, Some(3), vec![pull(8, 5)]),
            commit(3, Some(2), vec![]),
            commit(2, Some(1), vec![pull(7, 2)]),
            commit(1, None, vec![]),
        ],
    ));
    let got: Vec<_> = l
        .rows
        .iter()
        .map(|r| (r.how.kind, r.how.number, r.commits))
        .collect();
    assert_eq!(
        got,
        [
            ("pull", Some(8), 1),
            ("direct", None, 1),
            ("pull", Some(7), 1),
            ("direct", None, 1),
        ]
    );
    assert_eq!(l.older, None, "the root was reached");
    assert_eq!(l.github, "ok");
    assert_eq!(l.visibility, Visibility::Public);
    assert_eq!(l.rows[1].attention, ["straight"]);
    assert_eq!(l.rows[1].merged_by, "notApplicable");
    assert_eq!(l.rows[1].review.people, "none");
    assert_eq!(l.rows[0].title, "Change 8");
    assert_eq!(
        l.rows[0].url.as_deref(),
        Some("https://github.com/example/repo/pull/8")
    );
}

#[test]
fn a_rebase_merge_is_one_row_even_when_github_links_only_its_last_commit() {
    for linked in [true, false] {
        let mut p = pull(9, 4);
        p["recent"]["totalCount"] = json!(3);
        let mut commits: Vec<Value> = [(4, 3), (3, 2), (2, 1)]
            .into_iter()
            .map(|(n, parent)| {
                let pulls = if linked || n == 4 {
                    vec![p.clone()]
                } else {
                    vec![]
                };
                let mut c = commit(n, Some(parent), pulls);
                c["committedDate"] = json!("2026-01-01T00:00:00Z");
                c
            })
            .collect();
        commits.push(commit(1, None, vec![]));
        let l = built(&answer(4, commits));
        let got: Vec<_> = l.rows.iter().map(|r| (r.how.kind, r.commits)).collect();
        assert_eq!(got, [("pull", 3), ("direct", 1)], "linked: {linked}");
    }
}

#[test]
fn a_direct_commit_under_a_squash_merge_stays_direct() {
    let l = built(&answer(
        3,
        vec![
            commit(3, Some(2), vec![pull(9, 3)]),
            commit(2, Some(1), vec![]),
        ],
    ));
    assert_eq!(l.rows[1].how.kind, "direct");
}

#[test]
fn the_page_says_where_the_next_one_starts_and_does_not_split_a_rebase() {
    let l = built(&answer(2, vec![commit(2, Some(1), vec![pull(7, 2)])]));
    assert_eq!((l.rows.len(), l.older), (1, Some(oid(1))));

    let mut p = pull(9, 3);
    p["recent"]["totalCount"] = json!(3);
    let l = built(&answer(
        4,
        vec![
            commit(4, Some(3), vec![]),
            commit(3, Some(2), vec![p.clone()]),
            commit(2, Some(1), vec![p]),
        ],
    ));
    assert_eq!(l.rows.len(), 1);
    assert_eq!(l.older, Some(oid(3)), "the whole pull request is read next");
}

#[test]
fn only_a_merge_into_the_default_branch_is_a_merged_pull_request() {
    let r = one(|c| pr(c)["baseRefName"] = json!("develop"));
    assert_eq!((r.how.kind, r.how.number), ("otherBranch", Some(7)));
    assert_eq!(r.how.base.as_deref(), Some("develop"));
    assert_eq!(r.title, "commit 2");
    assert_eq!(r.review.people, "unknown");
    assert_eq!(r.attention, ["straight"]);
    // an open one, or one into another repository, is not how it landed
    assert_eq!(one(|c| pr(c)["merged"] = json!(false)).how.kind, "direct");
    let r = one(|c| pr(c)["baseRepository"]["nameWithOwner"] = json!("other/repo"));
    assert_eq!(r.how.kind, "direct");
    // not answered, or cut short, is not "direct"
    let r = one(|c| c["associatedPullRequests"] = Value::Null);
    assert_eq!((r.how.kind, r.merged_by), ("unknown", "unknown"));
    let r = one(|c| c["associatedPullRequests"] = json!({ "totalCount": 5, "nodes": [] }));
    assert_eq!(r.how.kind, "unknown");
    assert!(r.attention.is_empty());
}

#[test]
fn checks_are_read_at_the_merged_head_and_unknown_is_never_passed_or_missing() {
    fn rollup(c: &mut Value) -> &mut Value {
        &mut pr(c)["tip"]["nodes"][0]["commit"]["statusCheckRollup"]
    }
    let r = one(|c| *rollup(c) = json!({ "state": "FAILURE" }));
    assert_eq!((r.checks, r.attention), ("failed", vec!["checksFailed"]));
    let r = one(|c| *rollup(c) = Value::Null);
    assert_eq!((r.checks, r.attention), ("none", vec!["noChecks"]));
    assert_eq!(
        one(|c| *rollup(c) = json!({ "state": "PENDING" })).checks,
        "pending"
    );
    // the listed commit is not the head that was merged
    let r = one(|c| pr(c)["headRefOid"] = json!(oid(99)));
    assert_eq!(r.checks, "unknown");
    let r = one(|c| pr(c)["tip"] = Value::Null);
    assert_eq!(r.checks, "unknown");

    // an answer with errors: a null may be something refused
    let mut c = commit(2, Some(1), vec![]);
    c["statusCheckRollup"] = Value::Null;
    let mut body = answer(2, vec![c]);
    body["errors"] = json!([{ "type": "FORBIDDEN" }]);
    let l = built(&body);
    assert_eq!((l.github, l.rows[0].checks), ("partial", "unknown"));
    assert!(!l.notes.is_empty());
}

#[test]
fn reviews_separate_people_from_bots_and_never_count_the_opener() {
    let with = |list: Vec<(&str, &str, &str)>, total: usize| {
        let nodes: Vec<Value> = list
            .into_iter()
            .map(|(who, kind, state)| {
                json!({ "state": state, "submittedAt": "2026-01-01T12:00:00Z", "author": actor_json(who, kind) })
            })
            .collect();
        one(|c| pr(c)["reviews"] = json!({ "totalCount": total.max(nodes.len()), "nodes": nodes }))
            .review
    };
    let r = |people, bots| Review {
        people,
        bots,
        people_earlier: false,
        bots_earlier: false,
    };
    assert_eq!(with(vec![], 0), r("none", "none"));
    assert_eq!(
        with(vec![("owner", "User", "COMMENTED")], 0),
        r("none", "none")
    );
    assert_eq!(
        with(
            vec![("copilot-pull-request-reviewer", "Bot", "APPROVED")],
            0
        ),
        r("none", "approved")
    );
    assert_eq!(
        with(
            vec![("ann", "User", "APPROVED"), ("ann", "User", "COMMENTED")],
            0
        ),
        r("approved", "none")
    );
    assert_eq!(
        with(
            vec![
                ("ann", "User", "APPROVED"),
                ("bo", "User", "CHANGES_REQUESTED")
            ],
            0
        ),
        r("changesRequested", "none")
    );
    assert_eq!(
        with(vec![("ann", "User", "COMMENTED")], 40),
        r("unknown", "unknown")
    );
}

#[test]
fn an_approval_of_an_earlier_commit_is_said() {
    // (who, state, commit), against a pull request whose merged head is "head"
    let with = |list: &[(&str, &str, Option<&str>)], total: usize| {
        let nodes: Vec<Value> = list
            .iter()
            .map(|(who, state, at)| {
                json!({ "state": state, "submittedAt": "2026-01-01T12:00:00Z",
                    "commit": at.map(|oid| json!({ "oid": oid })), "author": actor_json(who, "User") })
            })
            .collect();
        one(|c| {
            pr(c)["headRefOid"] = json!("head");
            pr(c)["reviews"] = json!({ "totalCount": total.max(nodes.len()), "nodes": nodes });
        })
        .review
        .people_earlier
    };
    let old = ("ann", "APPROVED", Some("old"));
    assert!(with(&[old], 0));
    assert!(with(&[old, ("ann", "COMMENTED", Some("head"))], 0));
    assert!(!with(&[("ann", "APPROVED", Some("head"))], 0));
    assert!(!with(&[old, ("ann", "APPROVED", Some("head"))], 0));
    assert!(!with(&[old, ("bo", "APPROVED", Some("head"))], 0));
    assert!(!with(&[old, ("ann", "DISMISSED", Some("old"))], 0));
    assert!(!with(&[("ann", "APPROVED", None)], 0));
    // older reviews left out of the answer cannot be of a later commit
    assert!(with(&[old], 40));
    let bot = one(|c| {
        pr(c)["headRefOid"] = json!("head");
        pr(c)["reviews"] = json!({ "totalCount": 1, "nodes": [{ "state": "APPROVED",
            "submittedAt": "2026-01-01T12:00:00Z", "commit": { "oid": "old" },
            "author": actor_json("copilot-pull-request-reviewer", "Bot") }] });
    });
    assert!(bot.review.bots_earlier && !bot.review.people_earlier);
}

#[test]
fn who_merged_is_only_same_or_another_and_bots_are_labelled() {
    assert_eq!(one(|_| {}).merged_by, "same");
    let r = one(|c| pr(c)["mergedBy"] = json!({ "login": "someone-else" }));
    assert_eq!(r.merged_by, "another");
    assert_eq!(
        one(|c| pr(c)["mergedBy"] = Value::Null).merged_by,
        "unknown"
    );
    let r = one(|c| pr(c)["author"] = actor_json("dependabot", "Bot"));
    assert_eq!(r.bot, Some("dependabot"));
    let r = one(|c| pr(c)["author"] = actor_json("renovate", "Bot"));
    assert_eq!(r.bot, Some("renovate"));
    let sent = serde_json::to_string(&one(|_| {})).unwrap();
    assert!(
        !sent.contains("owner") && !sent.contains("example.invalid"),
        "{sent}"
    );
}

#[test]
fn agents_are_read_from_the_pull_request_and_its_commits() {
    let r = one(|c| {
        pr(c)["recent"] = json!({ "totalCount": 1, "nodes": [{ "commit": {
            "message": "w\n\nCo-Authored-By: Claude Opus <noreply@anthropic.com>" } }] });
    });
    assert_eq!(r.agents.len(), 1);
    assert_eq!(r.agents[0].agent, Agent::Claude);
    assert_eq!(r.models, ["Claude Opus"]);
    let r = one(|c| pr(c)["author"] = actor_json("copilot-swe-agent", "Bot"));
    assert_eq!(r.agents[0].agent, Agent::Copilot);
    assert!(one(|_| {}).agents.is_empty());
}

#[test]
fn only_a_model_name_is_kept_of_a_trailer() {
    let named = |lines: &str| {
        let message = format!("w\n\n{lines}");
        one(|c| c["message"] = json!(message)).models
    };
    let vendor = "<noreply@anthropic.com>";
    for (name, model) in [
        (format!("Claude Opus 5.6 {vendor}"), "Claude Opus 5.6"),
        (
            format!("Claude Opus 5.6 (private words) {vendor}"),
            "Claude Opus 5.6",
        ),
        (
            format!("Claude Sonnet private words {vendor}"),
            "Claude Sonnet",
        ),
        ("aider (gpt-4o) <aider@example.invalid>".into(), "gpt-4o"),
    ] {
        assert_eq!(named(&format!("Co-Authored-By: {name}")), [model], "{name}");
    }
    for name in [
        format!("Claude {vendor}"),
        "Claude Opus 5.6 <someone@example.invalid>".into(),
        "aider (some private words) <aider@example.invalid>".into(),
        "aider (jane@client.invalid) <aider@example.invalid>".into(),
        "aider (Client-acquisition) <aider@example.invalid>".into(),
        "aider (gptsecret) <aider@example.invalid>".into(),
    ] {
        assert!(
            named(&format!("Co-Authored-By: {name}")).is_empty(),
            "{name}"
        );
    }
    // the provider's path is dropped, and each word has to belong to a model's id
    for (id, model) in [
        (
            "openrouter/deepseek/deepseek-r1:free",
            Some("deepseek-r1:free"),
        ),
        ("ollama_chat/qwen3:30b", Some("qwen3:30b")),
        (
            "vertex_ai/claude-3-5-sonnet@20241022",
            Some("claude-3-5-sonnet@20241022"),
        ),
        (
            "bedrock/anthropic.claude-3-5-sonnet-20241022-v2:0",
            Some("anthropic.claude-3-5-sonnet-20241022-v2:0"),
        ),
        ("mistral/codestral-latest", Some("codestral-latest")),
        ("o3-mini", Some("o3-mini")),
        ("acme-corp/merger-plan/gpt-4", Some("gpt-4")),
        ("/work/secret/gpt-4", Some("gpt-4")),
        ("claude-for-acme-layoffs", None),
        ("gpt-4/acme-layoffs", None),
        ("jane@client.invalid", None),
        ("4o", None),
        ("gpt-4\u{e9}", None),
    ] {
        let line = format!("Co-Authored-By: aider ({id}) <aider@example.invalid>");
        assert_eq!(named(&line).first().map(String::as_str), model, "{id}");
    }
    let twice = format!("Co-Authored-By: Claude Opus 5.6 {vendor}\nCo-Authored-By: Claude Opus 5.6 {vendor}\nCo-Authored-By: Claude Haiku 5.5 {vendor}");
    assert_eq!(named(&twice), ["Claude Opus 5.6", "Claude Haiku 5.5"]);
}

fn item(id: &str, row_id: Option<&str>, refs: Vec<u32>) -> Item {
    Item {
        id: id.into(),
        text: format!("item {id}"),
        state: State::Done,
        kind: Kind::Checkbox,
        file: "ROADMAP.md".into(),
        line: 1,
        section: String::new(),
        refs,
        tag: None,
        hash: String::new(),
        row_id: row_id.map(str::to_string),
        full_text: None,
        depends: None,
        bare: None,
        source: Default::default(),
        done_when: None,
    }
}

#[test]
fn work_items_are_matched_by_id_or_citation_and_the_body_is_dropped() {
    let items = [
        item("i0", Some("U1"), vec![]),
        item("i1", Some("U12"), vec![]),
        item("i2", None, vec![7]),
        item("i3", None, vec![70]),
    ];
    let refs: Vec<&Item> = items.iter().collect();
    let mut c = commit(2, Some(1), vec![pull(7, 2)]);
    pr(&mut c)["body"] = json!("Closes U12. secretword, not XU1 or U1-b");
    let l = assemble(&answer(2, vec![c]), SLUG, &refs);
    let got: Vec<_> = l.rows[0]
        .items
        .iter()
        .map(|i| (i.item_id.as_str(), i.by))
        .collect();
    assert_eq!(got, [("i1", "id"), ("i2", "pull")]);
    assert!(l.items_checked);
    assert!(!serde_json::to_string(&l).unwrap().contains("secretword"));
    assert!(!built(&answer(2, vec![])).items_checked);
}

#[test]
fn an_empty_repository_and_one_without_history_say_so() {
    let l = built(&json!({ "data": { "repository": {
        "visibility": "PRIVATE", "defaultBranchRef": null, "object": null } } }));
    assert!(l.rows.is_empty());
    assert_eq!(l.notes, ["No commits yet"]);
    assert_eq!((l.default_branch, l.older), (None, None));
}

#[test]
fn a_query_that_fails_says_why() {
    let fail = |stdout: &str, stderr: &str| {
        let gh = |_: &[&str], _: u64, _: u64| {
            Some(Answer {
                success: false,
                stdout: stdout.into(),
                stderr: stderr.into(),
                truncated: false,
            })
        };
        query(&gh, SLUG, None).unwrap_err()
    };
    assert_eq!(
        fail(
            "",
            "To get started with GitHub CLI, please run:  gh auth login"
        ),
        "notSignedIn"
    );
    assert_eq!(
        fail(r#"{"errors":[{"type":"RATE_LIMITED"}]}"#, ""),
        "rateLimited"
    );
    assert_eq!(fail("", "HTTP 403: API rate limit exceeded"), "rateLimited");
    // a repository's name in GitHub's message is not a rate limit
    let named = "Could not resolve to a Repository with the name 'acme/rate_limit'.";
    let body = json!({ "data": { "repository": null }, "errors": [{ "type": "NOT_FOUND", "message": named }] });
    assert_eq!(
        fail(&body.to_string(), &format!("gh: {named}")),
        "unreadable"
    );
    assert_eq!(
        fail(r#"{"data":{"repository":null}}"#, "gh: not found"),
        "unreadable"
    );
    assert_eq!(
        query(&|_, _, _| None, SLUG, None).unwrap_err(),
        "unreadable"
    );
}

#[test]
fn file_flags_are_read_for_pull_requests_and_commits_and_failures_are_marked() {
    let gh = |args: &[&str], _: u64, _: u64| {
        assert_eq!(
            args[..5],
            ["api", "--hostname", "github.com", "--method", "GET"]
        );
        let file =
            json!({ "filename": ".github/workflows/ci.yml", "status": "modified", "patch": "+x" });
        let (success, body) = if args[5].contains("/pulls/1/") {
            (true, json!([file]))
        } else if args[5].contains("/commits/") {
            (
                true,
                json!({ "files": [{ "filename": "big.bin", "status": "modified" }] }),
            )
        } else {
            (false, json!({}))
        };
        Some(Answer {
            success,
            stdout: body.to_string(),
            stderr: String::new(),
            truncated: false,
        })
    };
    let f = change_files(&gh, "files/test", &oid(1), Some(1), None);
    assert_eq!((f.state, f.flags[0].kind), ("checked", "check-file"));
    let f = change_files(&gh, "files/test", &oid(2), None, None);
    assert_eq!(f.state, "partial");
    assert!(f.note.is_some());
    let f = change_files(&gh, "files/test", &oid(3), Some(2), None);
    assert_eq!(f.state, "notChecked");
}

#[test]
fn a_renamed_repository_keeps_its_pull_requests() {
    let mut p = pull(7, 2);
    p["baseRepository"]["nameWithOwner"] = json!("new/name");
    let mut body = answer(2, vec![commit(2, Some(1), vec![p])]);
    body["data"]["repository"]["nameWithOwner"] = json!("new/name");
    let l = built(&body);
    assert_eq!(l.rows[0].how.kind, "pull");
    assert_eq!(
        l.rows[0].url.as_deref(),
        Some("https://github.com/new/name/pull/7")
    );
    assert!(QUERY.contains("nameWithOwner\n    visibility"));
}

#[test]
fn a_pull_request_that_was_not_answered_is_not_a_direct_push() {
    let r = one(|c| c["associatedPullRequests"] = json!({ "totalCount": 1, "nodes": [null] }));
    assert_eq!((r.how.kind, r.review.people), ("unknown", "unknown"));
    assert!(!r.attention.contains(&"straight"));
    let r = one(|c| pr(c)["baseRepository"] = Value::Null);
    assert_eq!(r.how.kind, "unknown");

    let mut body = answer(2, vec![commit(2, Some(1), vec![])]);
    body["errors"] = json!([{ "type": "FORBIDDEN" }]);
    assert_eq!(built(&body).rows[0].how.kind, "unknown");
    // and an unanswered repository is not an empty one
    let l =
        built(&json!({ "errors": [{}], "data": { "repository": { "defaultBranchRef": null } } }));
    assert!(!l.notes.contains(&"No commits yet"), "{:?}", l.notes);
}

#[test]
fn a_failure_on_the_merged_commit_is_reported_beside_the_pull_request_checks() {
    let r = one(|c| c["statusCheckRollup"] = json!({ "state": "FAILURE" }));
    assert_eq!((r.checks, r.failed_after_merge), ("passed", true));
    assert_eq!(r.attention, ["failedAfterMerge"]);
    assert!(!one(|_| {}).failed_after_merge);
}

#[test]
fn only_reviews_given_before_the_merge_count() {
    let at = |when: Value| {
        one(|c| {
            pr(c)["reviews"] = json!({ "totalCount": 1, "nodes": [{
                "state": "APPROVED", "submittedAt": when, "author": actor_json("ann", "User") }] })
        })
        .review
        .people
    };
    assert_eq!(at(json!("2026-01-01T00:00:00Z")), "approved");
    assert_eq!(at(json!("2026-01-03T00:00:00Z")), "none");
    assert_eq!(at(Value::Null), "unknown");
}

#[test]
fn dependency_release_notes_and_other_repositories_do_not_link_items() {
    let items = [
        item("i0", Some("C4"), vec![]),
        Item {
            text: "blocked on other/lib#12".into(),
            ..item("i1", None, vec![12])
        },
        Item {
            text: "see example/repo#12".into(),
            ..item("i2", None, vec![12])
        },
        Item {
            text: "other/lib#12, then PR #12".into(),
            ..item("i3", None, vec![12])
        },
    ];
    let refs: Vec<&Item> = items.iter().collect();
    let linked = |edit: &dyn Fn(&mut Value)| {
        let mut c = commit(2, Some(1), vec![pull(12, 2)]);
        edit(&mut c);
        let l = assemble(&answer(2, vec![c]), SLUG, &refs);
        let ids: Vec<String> = l.rows[0].items.iter().map(|i| i.item_id.clone()).collect();
        ids
    };
    let notes = |c: &mut Value| {
        pr(c)["body"] = json!("feat: C4 diagrams");
        c["message"] = json!("Bump mermaid\n\n- C4 diagrams");
    };
    assert_eq!(linked(&notes), ["i0", "i2", "i3"]);
    let bot = |c: &mut Value| {
        notes(c);
        pr(c)["author"] = actor_json("dependabot", "Bot");
        c["author"]["email"] = json!("1+dependabot[bot]@users.noreply.github.com");
    };
    assert_eq!(linked(&bot), ["i2", "i3"]);
}

#[test]
fn a_very_large_history_is_cut_and_read_on_in_the_next_page() {
    let (t, p) = repo("main");
    let message = t.path().join("message");
    for n in 0..3 {
        std::fs::write(&message, format!("c{n}\n\n{}", "x".repeat(3 * 1024 * 1024))).unwrap();
        git(
            t.path(),
            &["commit", "-q", "--allow-empty", "-F", "message"],
        );
    }
    let first = read_with(&p, false, None, None, None).unwrap();
    assert_eq!(first.rows.len(), 2);
    let next = read_with(&p, false, first.older.as_deref(), None, None).unwrap();
    assert_eq!((next.rows[0].title.as_str(), next.older), ("c0", None));
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=a@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "git {args:?}");
}

fn repo(branch: &str) -> (tempfile::TempDir, Project) {
    let t = tempfile::tempdir().unwrap();
    git(t.path(), &["init", "-q"]);
    git(
        t.path(),
        &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
    );
    let p = Project {
        path: t.path().to_string_lossy().into_owned(),
        git: true,
        ..Default::default()
    };
    (t, p)
}

fn add(dir: &Path, message: &str) {
    git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
}

fn never(_: &[&str], _: u64, _: u64) -> Option<Answer> {
    panic!("gh must not be started")
}

#[test]
fn without_a_github_remote_the_first_parent_line_is_listed_and_nothing_is_claimed() {
    let (t, p) = repo("trunk");
    add(t.path(), "one");
    git(t.path(), &["checkout", "-q", "-b", "side"]);
    add(t.path(), "on the branch");
    git(t.path(), &["checkout", "-q", "trunk"]);
    git(
        t.path(),
        &["merge", "-q", "--no-ff", "-m", "merge side", "side"],
    );
    git(t.path(), &["checkout", "-q", "--detach"]);
    add(t.path(), "detached, not on the default branch");

    let l = read_with(&p, true, None, Some(&never), None).unwrap();
    assert_eq!(l.github, "noRemote");
    assert_eq!(l.notes, ["Not checked: no GitHub remote"]);
    assert_eq!(l.default_branch.as_deref(), Some("trunk"));
    let titles: Vec<_> = l.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["merge side", "one"]);
    for r in &l.rows {
        assert_eq!(
            (r.how.kind, r.checks, r.review.people, r.files.state),
            ("unknown", "unknown", "unknown", "notChecked")
        );
        assert!(r.attention.is_empty() && r.url.is_none());
    }
}

#[test]
fn an_empty_repository_has_no_rows_and_long_history_pages() {
    let (t, p) = repo("main");
    let l = read_with(&p, false, None, None, None).unwrap();
    assert!(l.rows.is_empty());
    assert!(l.notes.contains(&"No commits yet"), "{:?}", l.notes);
    for n in 0..LOCAL_COMMITS + 2 {
        add(t.path(), &format!("c{n}"));
    }
    let first = read_with(&p, false, None, None, None).unwrap();
    assert_eq!(first.rows.len(), LOCAL_COMMITS);
    let next = read_with(&p, false, first.older.as_deref(), None, None).unwrap();
    let titles: Vec<_> = next.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["c1", "c0"]);
    assert_eq!(next.older, None);
}

#[test]
fn with_lookups_off_gh_is_never_started_and_the_remote_branch_is_what_is_listed() {
    let (t, p) = repo("main");
    add(t.path(), "pushed");
    git(
        t.path(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/repo.git",
        ],
    );
    git(
        t.path(),
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    add(t.path(), "not pushed");
    let l = read_with(&p, false, None, Some(&never), None).unwrap();
    assert_eq!(l.github, "off");
    assert_eq!(l.rows.len(), 1);
    assert_eq!(l.rows[0].title, "pushed");
}

#[test]
fn a_github_read_is_one_query_with_fields_and_a_bounded_number_of_file_calls() {
    let (t, p) = repo("main");
    git(
        t.path(),
        &["remote", "add", "origin", "git@github.com:example/repo.git"],
    );
    let calls = Mutex::new(Vec::new());
    let n = EAGER_FILES as u32 + 5;
    let history: Vec<Value> = (1..=n)
        .rev()
        .map(|i| commit(i, (i > 1).then(|| i - 1), vec![]))
        .collect();
    let body = answer(n, history).to_string();
    let gh = |args: &[&str], _: u64, _: u64| {
        calls.lock().unwrap().push(args.join(" "));
        Some(Answer {
            success: true,
            stdout: if args[1] == "graphql" {
                body.clone()
            } else {
                r#"{"files":[]}"#.into()
            },
            stderr: String::new(),
            truncated: false,
        })
    };
    let l = read_with(&p, true, None, Some(&gh), None).unwrap();
    assert_eq!(l.rows.len() as u32, n);
    let calls = calls.into_inner().unwrap();
    assert!(calls.len() <= EAGER_FILES + 1, "{}", calls.len());
    assert!(calls[0].contains("-f owner=example -f name=repo -f at=HEAD -F first=60"));
    assert!(!QUERY.contains("mutation"));
    assert_eq!(l.rows[EAGER_FILES].files.state, "notChecked");
}

#[test]
fn only_commit_ids_and_numbers_are_passed_on() {
    let (_t, p) = repo("main");
    for bad in ["HEAD", "--all", "abc", "main:x"] {
        assert!(read(&p, false, Some(bad), None).is_err(), "{bad}");
        assert!(read_files(&p, false, bad, None, None).is_err(), "{bad}");
    }
    assert!(read_files(&p, false, &oid(1), Some(0), None).is_err());
    assert_eq!(
        read_files(&p, false, &oid(1), None, None).unwrap().state,
        "notChecked"
    );
}

/// Rows of one pull request whose rollups say `head` and `merged`, after the conclusions were read as `contexts`
/// (per commit id: the head is `oid(1007)`, the merged commit `oid(2)`; `None` means the read failed).
fn confirmed(head: &str, merged: &str, contexts: impl Fn(&str) -> Option<Value> + Sync) -> Row {
    let mut c = commit(2, Some(1), vec![pull(7, 2)]);
    pr(&mut c)["tip"]["nodes"][0]["commit"]["statusCheckRollup"] = json!({ "state": head });
    c["statusCheckRollup"] = json!({ "state": merged });
    let mut rows = assemble(&answer(2, vec![c]), SLUG, &[]).rows;
    let gh = |args: &[&str], _: u64, _: u64| {
        let commit = args.last().unwrap().strip_prefix("oid=").unwrap();
        contexts(commit).map(|c| Answer {
            success: true,
            stdout: json!({ "data": { "repository": { "object": { "statusCheckRollup": { "contexts": c } } } } })
                .to_string(),
            stderr: String::new(),
            truncated: false,
        })
    };
    confirm_failures(&mut rows, &gh, SLUG, Instant::now());
    rows.iter_mut().for_each(flag_attention);
    rows.remove(0)
}

fn contexts(conclusions: &[&str]) -> Value {
    let nodes: Vec<Value> = conclusions
        .iter()
        .map(|c| json!({ "__typename": "CheckRun", "status": "COMPLETED", "conclusion": c }))
        .collect();
    json!({ "totalCount": nodes.len(), "nodes": nodes })
}

#[test]
fn a_cancelled_check_is_not_a_failure_and_never_a_pass() {
    let head = |found: Value| confirmed("FAILURE", "SUCCESS", |_| Some(found.clone()));
    for only in [&["CANCELLED"][..], &["SUCCESS", "STALE", "SKIPPED"]] {
        let r = head(contexts(only));
        assert_eq!(
            (r.checks, r.attention),
            ("cancelled", vec!["checksCancelled"])
        );
        assert!(!r.unconfirmed);
    }
    // a real failure, a run still going, or nothing cancelled at all stays failed
    let status = json!({ "totalCount": 2, "nodes": [
        { "__typename": "CheckRun", "status": "COMPLETED", "conclusion": "CANCELLED" },
        { "__typename": "StatusContext", "state": "FAILURE" }] });
    let running = json!({ "totalCount": 2, "nodes": [
        { "__typename": "CheckRun", "status": "COMPLETED", "conclusion": "CANCELLED" },
        { "__typename": "CheckRun", "status": "IN_PROGRESS", "conclusion": null }] });
    for found in [
        contexts(&["CANCELLED", "FAILURE"]),
        contexts(&["TIMED_OUT"]),
        contexts(&["SUCCESS"]),
        status,
        running,
    ] {
        let r = head(found.clone());
        assert_eq!((r.checks, r.unconfirmed), ("failed", false), "{found}");
    }
    // not all read
    let mut cut = contexts(&["CANCELLED"]);
    cut["totalCount"] = json!(101);
    for found in [Some(cut), None] {
        let r = confirmed("FAILURE", "SUCCESS", |_| found.clone());
        assert_eq!((r.checks, r.unconfirmed), ("failed", true));
        assert_eq!(r.attention, ["checksFailed"]);
    }
}

#[test]
fn a_cancelled_check_on_the_merged_commit_is_a_plain_fact() {
    let r = confirmed("SUCCESS", "FAILURE", |oid_asked| {
        assert_eq!(oid_asked, oid(2));
        Some(contexts(&["CANCELLED"]))
    });
    assert_eq!(r.checks, "passed");
    assert!(r.cancelled_after_merge && !r.failed_after_merge);
    assert!(r.attention.is_empty());
    // cancelled at the head, really failed after the merge
    let r = confirmed("FAILURE", "FAILURE", |c| {
        Some(contexts(if c == oid(2) {
            &["FAILURE"]
        } else {
            &["CANCELLED"]
        }))
    });
    assert_eq!((r.checks, r.failed_after_merge), ("cancelled", true));
    assert_eq!(r.attention, ["checksCancelled", "failedAfterMerge"]);
}

#[test]
fn the_end_of_the_rate_limit_window_bounds_when_github_answered() {
    let mut body = answer(2, vec![]);
    assert_eq!(built(&body).answered_by, None);
    body["data"]["rateLimit"] = json!({ "resetAt": "1970-01-02T00:00:00Z" });
    assert_eq!(built(&body).answered_by, Some(86_400));
    assert!(QUERY.contains("rateLimit { resetAt }"));
}

#[test]
fn only_the_flags_of_a_wholly_read_change_are_saved() {
    let data = tempfile::tempdir().unwrap();
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let gh = |_: &[&str], _: u64, _: u64| {
        let n = asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // first a failure, then a file with no diff to read, then a whole answer
        let files = match n {
            1 => r#"[{"filename":"src/lib.rs","status":"modified"}]"#,
            _ => r#"[{"filename":".github/workflows/ci.yml","status":"modified","patch":"+a"}]"#,
        };
        Some(Answer {
            success: n > 0,
            stdout: files.into(),
            stderr: String::new(),
            truncated: false,
        })
    };
    let read = |fresh| {
        let store = Store {
            data_dir: data.path(),
            fresh,
        };
        let saved = store.open("files/saved");
        let files = change_files(&gh, "files/saved", &oid(9), Some(3), Some(&saved));
        saved.save();
        files
    };
    assert_eq!(read(false).state, "notChecked");
    assert_eq!(read(false).state, "partial");
    let whole = read(false);
    assert_eq!((whole.state, whole.flags.len()), ("checked", 1));
    assert_eq!(read(false), whole);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
    assert_eq!(read(true), whole);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 4);
}

#[test]
fn the_session_line_is_read_from_the_pull_request_wherever_it_stands() {
    let line = "Oratio-Run: 0123456789abcdef";
    let with = |body: String| one(|c| pr(c)["body"] = json!(body)).runs;
    assert_eq!(with(format!("Text\n\n{line}\n")), ["0123456789abcdef"]);
    // past the part of a long description that is matched against work items
    let long = "x\n".repeat(MAX_TEXT_BYTES);
    assert_eq!(with(format!("{long}{line}")).len(), 1);
    assert!(with(String::new()).is_empty());
    // a commit message is not the pull request's description
    let r = one(|c| c["message"] = json!(format!("Change\n\n{line}")));
    assert!(r.runs.is_empty());
}
