use super::*;
use crate::github_watch::PullChecks;
use crate::model::{Branch, Kind, Pr};
use crate::parse;
use crate::queue::{build_queue, item_hash};

fn row(n: usize, text: &str, state: State) -> Item {
    Item {
        id: format!("i{n}"),
        text: text.into(),
        state,
        kind: Kind::Checkbox,
        file: "ROADMAP.md".into(),
        line: n as u32,
        section: String::new(),
        refs: parse::pr_refs(text),
        tag: None,
        hash: item_hash(text),
        row_id: parse::row_id(text),
        full_text: None,
        depends: None,
        bare: None,
        source: Default::default(),
        done_when: None,
    }
}

fn given(rows: &[(&str, State)]) -> Given {
    let mut p = Project {
        default_branch: Some("main".into()),
        remote: Some("https://github.com/o/app.git".into()),
        ..Default::default()
    };
    let items = rows.iter().enumerate();
    p.items = items.map(|(n, (t, s))| row(n, t, *s)).collect();
    Given {
        project: p,
        ..Default::default()
    }
}

fn branch(name: &str, status: &str) -> Branch {
    Branch {
        name: name.into(),
        is_default: false,
        current: false,
        ahead: 1,
        behind: 0,
        last_commit_ts: 0,
        last_subject: String::new(),
        status: status.into(),
        pr: None,
        worktree: None,
    }
}

fn pull(number: u32, title: &str, branch: &str, is_draft: bool) -> Pr {
    Pr {
        number,
        title: title.into(),
        branch: branch.into(),
        fork: false,
        is_draft,
        url: String::new(),
        updated_at: String::new(),
        author: String::new(),
    }
}

fn session(branch: Option<&str>, status: &str) -> Session {
    Session {
        branch: branch.map(String::from),
        pid: 5,
        name: "s".into(),
        status: status.into(),
        waiting_for: None,
    }
}

fn job(id: u64, state: &str, pr: Option<u32>) -> Job {
    Job {
        id,
        state: state.into(),
        pr,
        stopped_at: None,
    }
}

fn checks(all: &[(u64, CheckState)]) -> Option<Look> {
    let pulls = all.iter().map(|(number, checks)| PullChecks {
        number: *number,
        head: "a".into(),
        checks: *checks,
    });
    Some(Look {
        pulls: pulls.collect(),
        ..Default::default()
    })
}

fn merged(branch: CheckState, number: u64) -> Option<Look> {
    let json = serde_json::json!({
        "branchHead": null, "branch": branch, "pulls": [],
        "merged": [{ "number": number, "mergeCommit": "d", "seen": 0 }],
    });
    Some(serde_json::from_value(json).unwrap())
}

/// The queue as the scan builds it, then the graph.
fn run(mut g: Given) -> Graph {
    g.project.queue = build_queue(&g.project);
    build(&g)
}

fn places(g: &Graph) -> Vec<(&str, Option<Place>)> {
    g.pieces.iter().map(|p| (&*p.key, p.place)).collect()
}

const A: Option<Place> = Some(Place::Approve);
const B: Option<Place> = Some(Place::Build);

#[test]
fn nothing_known_is_an_empty_graph() {
    assert_eq!(run(Given::default()), Graph::default());
}

#[test]
fn rows_that_can_start_or_wait_for_another_stand_on_approve() {
    let g = run(given(&[
        ("Q1 First thing", State::Todo),
        ("Q2 Second thing, depends on First thing", State::Todo),
        ("Sell the house", State::Blocked),
        ("Q4 Third thing, depends on Sell the house", State::Todo),
        ("Q5 Finished", State::Done),
        ("Ask the lawyer", State::Todo),
    ]));
    let want = [("row:Q1", A), ("row:Q2", A), ("row:Q4", A)];
    assert_eq!(places(&g), want);
    let waits = |n: usize| matches!(&g.pieces[n].signs[0].what, What::Row { waits: true, .. });
    assert_eq!([waits(0), waits(1), waits(2)], [false, true, true]);
    assert_eq!(g.held, 2, "the blocked one and the lawyer");
}

#[test]
fn every_state_of_a_pull_request_has_its_place() {
    use CheckState::*;
    for (draft, state, place) in [
        (false, Unknown, Place::PullOpen),
        (false, Pending, Place::Checks),
        (false, Failed, Place::Checks),
        (false, Passed, Place::Review),
        (false, NoChecks, Place::Review),
        (false, Skipped, Place::Review),
        (true, Unknown, Place::Build),
        (true, Failed, Place::Build),
        (true, Passed, Place::Build),
    ] {
        let mut g = given(&[("Q1 Thing (PR #7)", State::Partial)]);
        g.project.prs = vec![pull(7, "Work", "x", draft)];
        g.look = checks(&[(7, state)]);
        let g = run(g);
        assert_eq!(places(&g), [("row:Q1", Some(place))], "{draft} {state:?}");
        assert!(g.pieces[0].signs.iter().any(|s| s.by == Some(By::Number)
            && matches!(s.what, What::Pull { checks, .. } if checks == state)));
    }
    // not in what was read, and nothing read at all
    for look in [checks(&[(8, Passed)]), None] {
        let mut g = given(&[]);
        g.project.prs = vec![pull(7, "Work", "x", false)];
        g.look = look;
        assert_eq!(places(&run(g)), [("pull:7", Some(Place::PullOpen))]);
    }
}

#[test]
fn a_merge_waits_for_the_default_branch() {
    use CheckState::*;
    for (branch, waits) in [
        (Unknown, true),
        (Pending, true),
        (Failed, true),
        (Passed, true),
        (NoChecks, false),
        (Skipped, false),
    ] {
        let mut g = given(&[("Q1 Thing (PR #7)", State::Done)]);
        g.look = merged(branch, 7);
        let want: &[_] = if waits {
            &[("row:Q1", Some(Place::Merge))]
        } else {
            &[]
        };
        // `events` lets go of a merge once the branch passed with it: one that is still listed is newer than that
        assert_eq!(places(&run(g)), want, "{branch:?}");
    }
    let mut g = given(&[]);
    g.look = merged(Pending, 9);
    // the scan is older and still lists it as open: one piece, not two
    g.project.prs = vec![pull(9, "Work", "x", false)];
    assert_eq!(places(&run(g)), [("pull:9", Some(Place::Merge))]);
}

#[test]
fn every_state_of_a_runner_job_has_its_place_or_none() {
    for (state, place) in [
        ("queued", A),
        ("launching", B),
        ("building", B),
        ("PR open", Some(Place::Checks)),
        ("checks running", Some(Place::Checks)),
        ("in review", Some(Place::Review)),
        ("merged", Some(Place::Merge)),
        ("parked", None),
        ("blocked", None),
        ("needs decision", None),
        ("failed", None),
        ("a newer word", None),
    ] {
        let mut g = given(&[]);
        g.jobs = vec![job(4, state, None)];
        assert_eq!(places(&run(g)), [("job:4", place)], "{state}");
    }
    // a stopped job stands where it stopped
    for (at, place) in [
        ("queued", A),
        ("building", B),
        ("merged", Some(Place::Merge)),
        ("a newer word", None),
    ] {
        let mut g = given(&[]);
        g.jobs = vec![Job {
            stopped_at: Some(at.into()),
            ..job(4, "needs decision", None)
        }];
        assert_eq!(places(&run(g)), [("job:4", place)], "{at}");
    }
    let mut g = given(&[]);
    g.jobs = vec![job(4, "done", None)];
    assert_eq!(run(g), Graph::default());
}

#[test]
fn a_job_is_tied_by_its_pull_request_alone() {
    let rows = [
        ("Q1 Thing (PR #7)", State::Partial),
        ("Q2 Other", State::Todo),
    ];
    // the pull request is open, or was not read
    for prs in [vec![pull(7, "Work", "x", false)], vec![]] {
        let mut g = given(&rows);
        g.project.prs = prs;
        g.jobs = vec![job(2, "in review", Some(7)), job(1, "building", None)];
        let g = run(g);
        let want = [("row:Q2", A), ("row:Q1", Some(Place::Review)), ("job:1", B)];
        let mut got = places(&g);
        got.sort();
        let mut want = want.to_vec();
        want.sort();
        assert_eq!(got, want);
    }
    // a pull request of no row
    let mut g = given(&[]);
    g.project.prs = vec![pull(7, "Work", "x", false)];
    g.jobs = vec![job(2, "needs decision", Some(7))];
    let g = run(g);
    assert_eq!(places(&g), [("pull:7", Some(Place::PullOpen))]);
    assert_eq!(g.pieces[0].signs.len(), 2);
}

#[test]
fn the_sign_further_along_wins_and_both_stay() {
    let mut g = given(&[("Q1 Thing (PR #7)", State::Partial)]);
    g.project.prs = vec![pull(7, "Work", "claude/x", false)];
    g.project.branches = vec![branch("claude/x", "active")];
    g.look = checks(&[(7, CheckState::Passed)]);
    g.sessions = vec![session(Some("claude/x"), "busy")];
    g.jobs = vec![job(2, "building", Some(7))];
    let g = run(g);
    assert_eq!(places(&g), [("row:Q1", Some(Place::Review))]);
    let signs: Vec<_> = g.pieces[0].signs.iter().map(|s| s.place).collect();
    // the row is claimed, so it says nothing; then the branch, the pull request, the session and the job
    assert_eq!(signs, [None, B, Some(Place::Review), B, B]);
}

#[test]
fn a_row_id_in_a_branch_or_a_title_ties_the_work() {
    let rows = [
        ("AO1 Old", State::Done),
        ("AO4 Sessions on Home", State::Todo),
        ("AO41 Something else", State::Todo),
        ("HD-13 A third", State::Todo),
    ];
    let tied = |g: Given| -> Vec<(String, Option<By>)> {
        let of_work = |p: Piece| Some((p.key, p.signs.get(1)?.by));
        run(g).pieces.into_iter().filter_map(of_work).collect()
    };
    for (name, want) in [
        ("queue/ao4-live", "row:AO4"),
        ("AO4", "row:AO4"),
        ("fix/hd-13", "row:HD-13"),
    ] {
        let mut g = given(&rows);
        g.project.branches = vec![branch(name, "active")];
        assert_eq!(tied(g), [(want.to_string(), Some(By::Branch))], "{name}");
    }
    for name in ["queue/ao4x", "hd-131", "queue/xao4"] {
        let mut g = given(&rows);
        g.project.branches = vec![branch(name, "active")];
        assert_eq!(tied(g), [], "{name}");
    }
    let mut g = given(&rows);
    g.project.prs = vec![pull(7, "AO4: sessions", "x", false)];
    assert_eq!(tied(g), [("row:AO4".into(), Some(By::Title))]);
    // work that goes on for a row that is done still shows it, and a branch left behind does not
    let mut g = given(&rows);
    g.project.branches = vec![branch("queue/ao1", "active")];
    assert_eq!(tied(g.clone()), []);
    assert!(!run(g.clone()).pieces.iter().any(|p| p.item_id.is_none()));
    g.sessions = vec![session(Some("queue/ao1"), "waiting")];
    assert_eq!(tied(g), [("row:AO1".into(), Some(By::Branch))]);
}

#[test]
fn one_row_stands_for_its_id_and_another_repositorys_number_is_not_ours() {
    let mut g = given(&[
        ("Q1 Told here, see other/repo#7", State::Todo),
        ("Q1 Told there too", State::Todo),
    ]);
    g.project.prs = vec![pull(7, "Q1", "x", true)];
    let g = run(g);
    let work: Vec<_> = g.pieces.iter().filter(|p| p.place == B).collect();
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].signs[1].by, Some(By::Title));
    let keys: HashSet<_> = g.pieces.iter().map(|p| &p.key).collect();
    assert_eq!(keys.len(), g.pieces.len(), "every key once");
}

#[test]
fn branches_and_sessions_without_a_row() {
    let mut g = given(&[]);
    let mut kept = branch("kept", "merged");
    kept.worktree = Some("/w".into());
    g.project.branches = vec![
        branch("new", "active"),
        branch("old", "stale"),
        branch("in", "merged"),
        kept,
    ];
    g.sessions = vec![
        session(None, "idle"),
        session(Some("main"), "busy"),
        session(Some("in"), "idle"),
    ];
    let x = run(g.clone());
    assert_eq!(places(&x), [("branch:new", B), ("session:5", B)]);
    assert_eq!(x.old_branches, 1);
    // a session that is open there, idle or not, keeps it in sight
    g.sessions = vec![session(Some("old"), "idle")];
    let x = run(g.clone());
    assert_eq!(places(&x), [("branch:new", B), ("branch:old", B)]);
    assert_eq!(x.old_branches, 0);
    // somebody works on the old one
    g.sessions = vec![session(Some("old"), "busy")];
    let x = run(g);
    assert_eq!(places(&x), [("branch:new", B), ("branch:old", B)]);
    assert_eq!(x.old_branches, 0);
}

#[test]
fn a_worktree_and_the_runners_branch_are_building() {
    let mut g = given(&[
        ("Feed the llama daily", State::Todo),
        ("Brush the quick fox", State::Todo),
    ]);
    let mut fresh = branch("claude/feed-llama", "merged");
    fresh.worktree = Some("/w".into());
    g.project.branches = vec![fresh];
    g.project.runner_branches = vec!["queue/brush-the-quick-fox-j3a1".into()];
    let g = run(g);
    assert_eq!(g.pieces.len(), 2);
    assert!(g.pieces.iter().all(|p| p.place == B));
    assert!(g.pieces.iter().all(|p| p.signs[1].by == Some(By::Words)));
}

#[test]
fn keys_stay_when_rows_move() {
    let a = run(given(&[
        ("Plain row", State::Todo),
        ("Q1 Named", State::Todo),
    ]));
    let b = run(given(&[
        ("New row", State::Todo),
        ("Q1 Named, edited", State::Todo),
        ("Plain row", State::Todo),
    ]));
    for p in &a.pieces {
        assert!(b.pieces.iter().any(|x| x.key == p.key), "{}", p.key);
    }
}

#[test]
fn the_window_reads_these_names() {
    let mut g = given(&[("Q1 Thing (PR #7)", State::Todo)]);
    g.project.prs = vec![pull(7, "Work", "x", false)];
    g.project.branches = vec![branch("x", "active")];
    g.sessions = vec![session(Some("x"), "busy")];
    g.jobs = vec![job(2, "building", Some(7))];
    g.look = merged(CheckState::NoChecks, 1);
    let row = |hold| serde_json::json!({ "from": "row", "state": "todo", "waits": false, "reason": hold, "place": null, "by": null });
    assert_eq!(
        serde_json::to_value(run(g)).unwrap(),
        serde_json::json!({ "pieces": [{ "key": "row:Q1", "itemId": "i0", "place": "pullOpen", "signs": [
            row("claimed by open pull request #7"),
            { "from": "branch", "name": "x", "worktree": false, "runner": false, "place": "build", "by": "number" },
            { "from": "pull", "number": 7, "draft": false, "checks": "unknown", "place": "pullOpen", "by": "number" },
            { "from": "session", "branch": "x", "pid": 5, "name": "s", "status": "busy", "waitingFor": null, "place": "build", "by": "number" },
            { "from": "job", "id": 2, "state": "building", "stoppedAt": null, "pr": 7, "place": "build", "by": null },
        ] }], "held": 0, "oldBranches": 0 })
    );
}

#[test]
fn a_row_that_mentions_another_rows_id_keeps_its_own_branch() {
    for name in [
        "queue/document-the-ao3-watcher-j1a1",
        "claude/document-ao3-watcher",
    ] {
        let mut g = given(&[
            ("AO3 Watch GitHub", State::Todo),
            ("Document the AO3 watcher", State::Todo),
        ]);
        g.project.runner_branches = vec![name.into()];
        let g = run(g);
        let work = g.pieces.iter().find(|p| p.place == B).unwrap();
        assert_eq!(work.item_id.as_deref(), Some("i1"), "{name}");
        assert_eq!(work.signs[1].by, Some(By::Words));
        assert_eq!((g.pieces.len(), g.held), (2, 0));
    }
    // both by its id and by its words: the other row only mentions it
    let mut g = given(&[
        ("AO3 Watch GitHub", State::Todo),
        ("AO5 Tray after AO3 watch", State::Todo),
    ]);
    g.project.branches = vec![branch("claude/ao3-watch", "active")];
    let g = run(g);
    let work: Vec<_> = g.pieces.iter().filter(|p| p.place == B).collect();
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].key, "row:AO3");
}

#[test]
fn a_forks_branch_is_not_the_one_with_that_name_here() {
    let mut g = given(&[("AO4 Sessions", State::Todo)]);
    let fork = |n, title| Pr {
        fork: true,
        ..pull(n, title, "patch-1", false)
    };
    g.project.prs = vec![fork(5, "AO4: sessions"), fork(9, "Fix a typo")];
    g.project.branches = vec![branch("patch-1", "active")];
    g.look = checks(&[(5, CheckState::Pending), (9, CheckState::Passed)]);
    let want = [
        ("row:AO4", Some(Place::Checks)),
        ("branch:patch-1", B),
        ("pull:9", Some(Place::Review)),
    ];
    assert_eq!(places(&run(g)), want);
}
