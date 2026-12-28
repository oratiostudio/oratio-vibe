use super::*;
use crate::activity::PullRecord;
use crate::agents::{Agent, Confidence, Match, Role, Signal};
use crate::scan::{scan_project, ScanOptions};
use std::process::Command;

const DAY: i64 = 86_400;
const T0: i64 = 1_700_006_400; // midnight UTC
const CLAUDE: &str = "Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>";

fn git(dir: &Path, ts: i64, args: &[&str]) -> String {
    let date = format!("{ts} +0000");
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(r: &Path, ts: i64, roadmap: &str, message: &str) {
    std::fs::write(r.join("ROADMAP.md"), roadmap).unwrap();
    git(r, ts, &["add", "-A"]);
    git(r, ts, &["commit", "-q", "--allow-empty", "-m", message]);
}

fn scan(r: &Path) -> Project {
    let opts = ScanOptions { use_gh: false };
    scan_project(&r.to_string_lossy(), &opts).unwrap()
}

fn activity(pulls: Vec<PullRecord>) -> RepoActivity {
    RepoActivity {
        github: "ok".into(),
        agents: vec![],
        pulls,
        unknown: Default::default(),
        conflicts: 0,
        limited: false,
        older_pulls: false,
        pulls_since: None,
    }
}

fn repo() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    git(t.path(), T0, &["init", "-q", "-b", "main"]);
    t
}

/// Three days: two open rows and one already done; the first is ticked by an agent commit, the second by hand.
fn three_days() -> tempfile::TempDir {
    let t = repo();
    let r = t.path();
    commit(
        r,
        T0,
        "# Plan\n- [x] Old work already done\n- [ ] Build the login page\n- [ ] Write the export tool\n",
        "plan",
    );
    commit(
        r,
        T0 + DAY,
        "# Plan\n- [x] Old work already done\n- [x] Build the login page (PR #7)\n- [ ] Write the export tool\n",
        &format!("login\n\n{CLAUDE}"),
    );
    commit(
        r,
        T0 + 3 * DAY,
        "# Plan\n- [x] Old work already done\n- [x] Build the login page (PR #7)\n- [x] Write the export tool, as CSV\n",
        "by hand",
    );
    t
}

fn item<'a>(t: &'a Timeline, start: &str) -> &'a DoneItem {
    t.done.iter().find(|d| d.text.starts_with(start)).unwrap()
}

#[test]
fn progress_and_finished_items_come_from_history() {
    let t = three_days();
    let p = scan(t.path());
    let got = read(&p, &activity(vec![]));
    assert_eq!(got.status, "ok");
    assert!(!got.limited && !got.incomplete);
    let series: Vec<_> = got
        .points
        .iter()
        .map(|p| (p.ts, p.counts.done, p.counts.todo, p.percent))
        .collect();
    assert_eq!(
        series,
        [
            (T0, 1, 2, 33),
            (T0 + DAY, 2, 1, 67),
            (T0 + 3 * DAY, 3, 0, 100)
        ]
    );

    // the row ticked with its pull request added, and the one reworded on ticking, keep their first date
    let login = item(&got, "Build the login page");
    assert_eq!(login.done_at, Some(T0 + DAY));
    assert_eq!(login.open_secs, Some(DAY));
    assert_eq!(login.source, Source::Commit);
    assert_eq!(login.agents[0].agent, Agent::Claude);
    assert_eq!(login.lead_time_secs, None);

    let export = item(&got, "Write the export tool");
    assert_eq!(export.open_secs, Some(3 * DAY));
    assert_eq!(export.source, Source::Commit);
    assert!(export.agents.is_empty(), "no signal is unknown");

    let old = item(&got, "Old work");
    assert_eq!((old.done_at, old.source), (None, Source::None));
    assert_eq!(got.done.last().unwrap().text, old.text);
}

fn pull(number: u32, state: PullState, merged_at: i64, lead: i64, agent: Agent) -> PullRecord {
    PullRecord {
        number,
        title: String::new(),
        branch: String::new(),
        url: String::new(),
        state,
        commits: 1,
        commits_read: true,
        merged_at: Some(merged_at),
        lead_time_secs: Some(lead),
        agents: vec![Attribution {
            agent,
            role: Role::Authored,
            confidence: Confidence::High,
            signals: vec![Match {
                signal: Signal::CoAuthorTrailer,
                role: Role::Authored,
                confidence: Confidence::High,
            }],
        }],
        conflict: false,
    }
}

#[test]
fn merged_pull_requests_are_listed_oldest_first_with_the_cut() {
    let t = three_days();
    let p = scan(t.path());
    let mut unread = pull(9, PullState::Merged, T0 + DAY, 0, Agent::Codex);
    unread.lead_time_secs = None;
    let mut cut = activity(vec![
        pull(8, PullState::Merged, T0 + 2 * DAY, 60, Agent::Codex),
        pull(7, PullState::Open, T0, 1, Agent::Cursor),
        unread,
    ]);
    cut.pulls_since = Some(T0);
    let got = read(&p, &cut);
    let merged: Vec<_> = got
        .merged
        .iter()
        .map(|m| (m.number, m.merged_at, m.lead_time_secs))
        .collect();
    assert_eq!(merged, [(9, T0 + DAY, None), (8, T0 + 2 * DAY, Some(60))]);
    assert_eq!(got.merged_since, Some(T0));
}

#[test]
fn a_cited_merged_pull_request_gives_lead_time_and_agent() {
    let t = three_days();
    let p = scan(t.path());
    let pulls = vec![
        pull(7, PullState::Merged, T0 + DAY, 3600, Agent::Cursor),
        pull(8, PullState::Merged, T0 + DAY, 60, Agent::Codex),
    ];
    let got = read(&p, &activity(pulls));
    let login = item(&got, "Build the login page");
    assert_eq!(login.pulls, [7]);
    assert_eq!(login.source, Source::Pulls);
    assert_eq!(login.lead_time_secs, Some(3600));
    // the pull request wins over the ticking commit
    assert_eq!(login.agents.len(), 1);
    assert_eq!(login.agents[0].agent, Agent::Cursor);

    let abandoned = vec![pull(7, PullState::Abandoned, 0, 1, Agent::Cursor)];
    let got = read(&p, &activity(abandoned));
    assert_eq!(item(&got, "Build the login page").source, Source::Commit);
}

#[test]
fn a_cut_history_says_so_and_dates_nothing_it_did_not_see() {
    let t = three_days();
    let p = scan(t.path());
    let got = read_bounded(&p, &activity(vec![]), 2);
    assert!(got.limited);
    assert_eq!(got.points.len(), 2);
    assert_eq!(item(&got, "Build the login page").done_at, None);
    assert_eq!(
        item(&got, "Write the export tool").done_at,
        Some(T0 + 3 * DAY)
    );
}

#[test]
fn a_row_moved_between_tracker_files_keeps_its_date() {
    let t = repo();
    let r = t.path();
    commit(
        r,
        T0,
        "- [ ] Move me to the archive\n- [ ] Stay here\n",
        "a",
    );
    commit(
        r,
        T0 + DAY,
        "- [x] Move me to the archive\n- [ ] Stay here\n",
        "b",
    );
    std::fs::write(r.join("TODO.md"), "- [x] Move me to the archive\n").unwrap();
    commit(r, T0 + 2 * DAY, "- [ ] Stay here\n", "c");
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done.len(), 1);
    assert_eq!(got.done[0].file, "TODO.md");
    assert_eq!(got.done[0].done_at, Some(T0 + DAY));
    assert_eq!(got.points.last().unwrap().counts.total(), 2);
}

#[test]
fn a_merged_branch_counts_when_it_landed() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] Ship the thing\n", "plan");
    git(r, T0, &["checkout", "-q", "-b", "work"]);
    commit(r, T0 + DAY, "- [x] Ship the thing\n", "tick");
    git(r, T0, &["checkout", "-q", "main"]);
    git(
        r,
        T0 + 2 * DAY,
        &["merge", "-q", "--no-ff", "work", "-m", "merge"],
    );
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done[0].done_at, Some(T0 + 2 * DAY));
    assert_eq!(got.points.len(), 2);
}

#[test]
fn nothing_to_read_is_said() {
    let t = repo();
    let r = t.path();
    let a = activity(vec![]);
    assert_eq!(read(&scan(r), &a).status, "no-tracker");
    std::fs::write(r.join("ROADMAP.md"), "- [ ] Not committed yet\n").unwrap();
    assert!(read(&scan(r), &a).status.starts_with("error"), "no HEAD");
    git(r, T0, &["commit", "-q", "--allow-empty", "-m", "empty"]);
    assert_eq!(read(&scan(r), &a).status, "no-history");
    let mut p = scan(r);
    p.remote_only = true;
    assert_eq!(read(&p, &a).status, "remote-only");
}

#[test]
fn only_paths_inside_the_project_are_read() {
    assert!(safe("docs/ROADMAP.md"));
    assert!(!safe("../ROADMAP.md"));
    assert!(!safe("/etc/ROADMAP.md"));
    assert!(!safe(""));
}

#[test]
fn correcting_the_wording_of_a_finished_row_keeps_its_date() {
    let t = repo();
    let r = t.path();
    commit(
        r,
        T0,
        "- [ ] Build the login pgae\n- [x] Release 1.2 notes\n",
        "a",
    );
    commit(
        r,
        T0 + DAY,
        "- [x] Build the login pgae\n",
        &format!("tick\n\n{CLAUDE}"),
    );
    commit(r, T0 + 9 * DAY, "- [x] Build the login page\n", "typo");
    let got = read(&scan(r), &activity(vec![]));
    let d = &got.done[0];
    assert_eq!((d.done_at, d.open_secs), (Some(T0 + DAY), Some(DAY)));
    assert_eq!(d.agents[0].agent, Agent::Claude);
}

#[test]
fn a_repeated_row_id_does_not_swap_history() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] C1 runner crate\n", "a");
    commit(r, T0 + DAY, "- [x] C1 runner crate\n", "b");
    commit(
        r,
        T0 + 4 * DAY,
        "- [ ] C1 follow-up\n- [x] C1 runner crate\n",
        "c",
    );
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done.len(), 1);
    assert_eq!(got.done[0].done_at, Some(T0 + DAY));
    assert_eq!(got.done[0].open_secs, Some(DAY));
}

#[test]
fn a_tracker_that_arrives_ticked_dates_nothing() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] Stay here\n", "a");
    std::fs::write(
        r.join("TODO.md"),
        "- [x] Imported long ago\n- [ ] Imported open\n",
    )
    .unwrap();
    commit(r, T0 + DAY, "- [ ] Stay here\n", "import");
    std::fs::write(
        r.join("TODO.md"),
        "- [x] Imported long ago\n- [x] Imported open\n",
    )
    .unwrap();
    commit(r, T0 + 2 * DAY, "- [ ] Stay here\n", "tick");
    let got = read(&scan(r), &activity(vec![]));
    let old = item(&got, "Imported long ago");
    assert_eq!((old.done_at, old.source), (None, Source::None));
    let open = item(&got, "Imported open");
    assert_eq!((open.done_at, open.open_secs), (Some(T0 + 2 * DAY), None));
}

#[test]
fn a_tick_merged_from_a_branch_is_read_from_the_commit_that_made_it() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] Ship the thing\n", "plan");
    git(r, T0, &["checkout", "-q", "-b", "work"]);
    commit(
        r,
        T0 + DAY,
        "- [x] Ship the thing\n",
        &format!("tick\n\n{CLAUDE}"),
    );
    commit(
        r,
        T0 + DAY,
        "- [x] Ship the thing\n\nA note.\n",
        "note by hand",
    );
    git(r, T0, &["checkout", "-q", "main"]);
    git(
        r,
        T0 + 2 * DAY,
        &["merge", "-q", "--no-ff", "work", "-m", "merge"],
    );
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done[0].source, Source::Commit);
    assert_eq!(got.done[0].agents[0].agent, Agent::Claude);
}

#[test]
fn lead_time_needs_every_cited_pull_request() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] Two pulls (PR #7, PR #8)\n", "a");
    commit(r, T0 + DAY, "- [x] Two pulls (PR #7, PR #8)\n", "b");
    let p = scan(r);
    let seven = pull(7, PullState::Merged, T0 + DAY, 3600, Agent::Cursor);
    let mut eight = pull(8, PullState::Merged, T0 + DAY, 60, Agent::Cursor);
    let got = read(&p, &activity(vec![seven.clone(), eight.clone()]));
    assert_eq!(got.done[0].lead_time_secs, Some(3600));
    eight.lead_time_secs = None;
    let got = read(&p, &activity(vec![seven.clone(), eight]));
    assert_eq!(got.done[0].lead_time_secs, None);

    // #8 is older than the pull requests read
    let mut cut = activity(vec![seven]);
    assert!(!read(&p, &cut).pulls_limited);
    cut.older_pulls = true;
    let got = read(&p, &cut);
    assert!(got.pulls_limited);
    assert_eq!(got.done[0].lead_time_secs, None);
}

#[test]
fn a_cut_history_does_not_say_since_when_a_row_was_open() {
    let t = three_days();
    let got = read_bounded(&scan(t.path()), &activity(vec![]), 2);
    assert_eq!(item(&got, "Write the export tool").open_secs, None);
}

#[test]
fn a_commit_dated_early_does_not_go_back_in_time() {
    let t = repo();
    let r = t.path();
    commit(
        r,
        T0 + 2 * DAY,
        "- [ ] One thing\n- [ ] Another thing\n",
        "a",
    );
    commit(r, T0, "- [x] One thing\n- [ ] Another thing\n", "skewed");
    commit(
        r,
        T0 + 2 * DAY,
        "- [x] One thing\n- [x] Another thing\n",
        "c",
    );
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.points.len(), 1);
    assert_eq!(item(&got, "One thing").done_at, Some(T0 + 2 * DAY));
}

#[test]
fn a_partial_clone_is_not_fetched_into() {
    let t = three_days();
    git(t.path(), T0, &["config", "uploadpack.allowFilter", "true"]);
    let into = tempfile::tempdir().unwrap();
    let source = t.path().to_string_lossy().replace('\\', "/");
    let url = format!("file:///{}", source.trim_start_matches('/'));
    git(
        into.path(),
        T0,
        &["clone", "-q", "--filter=blob:none", &url, "c"],
    );
    let clone = into.path().join("c");
    let packs = || {
        std::fs::read_dir(clone.join(".git/objects/pack"))
            .unwrap()
            .count()
    };
    let before = packs();
    let got = read(&scan(&clone), &activity(vec![]));
    assert_eq!(packs(), before, "reading wrote to the repository");
    assert!(got.incomplete);
    // what was ticked while a version was missing is not dated
    assert!(got.done.iter().all(|d| d.done_at.is_none()));

    assert!(would_fetch(&clone, "git version 2.44.0"));
    assert!(would_fetch(&clone, "unreadable"));
    assert!(!would_fetch(&clone, "git version 2.45.0"));
    assert!(!would_fetch(t.path(), "git version 2.31.0"));
}

/// Commits `versions` on a branch and merges it into `main`.
fn on_branch(r: &Path, versions: &[(&str, &str)]) {
    git(r, T0, &["checkout", "-q", "-b", "work"]);
    for (roadmap, message) in versions {
        commit(r, T0 + DAY, roadmap, message);
    }
    git(r, T0, &["checkout", "-q", "main"]);
    let merge = ["merge", "-q", "--no-ff", "work", "-m", "merge"];
    git(r, T0 + 2 * DAY, &merge);
}

#[test]
fn a_repeated_row_id_does_not_credit_the_wrong_commit_on_a_branch() {
    let t = repo();
    let r = t.path();
    let open = "- [x] C1 runner crate\n- [ ] C1 follow-up\n";
    commit(r, T0, open, "plan");
    let noted = format!("{open}\nA note.\n");
    on_branch(
        r,
        &[
            (&noted, &format!("note\n\n{CLAUDE}")),
            ("- [x] C1 runner crate\n- [x] C1 follow-up\n", "tick"),
        ],
    );
    let got = read(&scan(r), &activity(vec![]));
    assert!(item(&got, "C1 follow-up").agents.is_empty());

    // added already ticked: an older row with the same id is another row
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [x] C1 runner crate\n", "plan");
    on_branch(
        r,
        &[
            (
                "- [x] C1 runner crate\n\nA note.\n",
                &format!("note\n\n{CLAUDE}"),
            ),
            ("- [x] C1 runner crate\n- [x] C1 follow-up\n", "add"),
        ],
    );
    let got = read(&scan(r), &activity(vec![]));
    assert!(item(&got, "C1 follow-up").agents.is_empty());
}

#[test]
fn a_tick_from_a_branch_survives_later_rewording_and_moving() {
    // the wording fixed in place; the row moved out, leaving its file without rows
    for (file, text) in [
        ("ROADMAP.md", "- [x] Ship the thing\n"),
        ("TODO.md", "- [x] Ship the thign\n"),
    ] {
        let t = repo();
        let r = t.path();
        commit(r, T0, "- [ ] Ship the thign\n", "plan");
        on_branch(
            r,
            &[("- [x] Ship the thign\n", &format!("tick\n\n{CLAUDE}"))],
        );
        std::fs::write(r.join("ROADMAP.md"), "# Plan\n").unwrap();
        std::fs::write(r.join(file), text).unwrap();
        git(r, T0 + 3 * DAY, &["add", "-A"]);
        git(r, T0 + 3 * DAY, &["commit", "-q", "-m", "tidy"]);
        let got = read(&scan(r), &activity(vec![]));
        assert_eq!(got.done[0].file, file);
        assert_eq!(got.done[0].done_at, Some(T0 + 2 * DAY), "{file}");
        assert_eq!(got.done[0].agents[0].agent, Agent::Claude, "{file}");
    }
}

#[test]
fn a_tick_further_back_than_the_commits_looked_at_is_unknown() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "- [ ] Ship the thing\n", "plan");
    let mut versions = vec![("- [x] Ship the thing\n".to_string(), "tick".to_string())];
    for n in 0..MAX_BRANCH_COMMITS {
        versions.push((
            format!("- [x] Ship the thing\n\nNote {n}.\n"),
            format!("note\n\n{CLAUDE}"),
        ));
    }
    let versions: Vec<(&str, &str)> = versions
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    on_branch(r, &versions);
    let got = read(&scan(r), &activity(vec![]));
    assert!(got.done[0].agents.is_empty());
}

#[test]
fn rows_with_the_same_text_keep_their_own_dates() {
    let t = repo();
    let r = t.path();
    commit(r, T0, "## B\n- [ ] Write the tests\n", "a");
    commit(r, T0 + DAY, "## B\n- [x] Write the tests\n", "b");
    commit(
        r,
        T0 + 4 * DAY,
        "## A\n- [ ] Write the tests\n## B\n- [x] Write the tests\n",
        "c",
    );
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done.len(), 1);
    assert_eq!(got.done[0].done_at, Some(T0 + DAY));
}

#[test]
fn following_renames_in_the_git_config_changes_nothing() {
    let t = repo();
    let r = t.path();
    git(r, T0, &["config", "log.follow", "true"]);
    std::fs::write(r.join("notes.md"), "- [ ] One thing\n").unwrap();
    git(r, T0, &["add", "-A"]);
    git(r, T0, &["commit", "-q", "-m", "a"]);
    git(r, T0 + DAY, &["mv", "notes.md", "ROADMAP.md"]);
    git(r, T0 + DAY, &["commit", "-q", "-m", "rename"]);
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.status, "ok");
    assert_eq!(got.points.len(), 1);
}

#[test]
fn rows_with_one_title_and_other_checks_are_ticked_apart() {
    let role = parse::role_for("ROADMAP.md").unwrap();
    let md = "# Roadmap\n- [x] Docs (done when: the export opens)\n- [ ] Docs (done when: the import opens)\n";
    let rows = parse::parse_markdown("ROADMAP.md", md, &role);
    assert_eq!(rows[0].title(), rows[1].title());
    assert!(ticked_in(&rows, &rows[0]) && !ticked_in(&rows, &rows[1]));
}

#[test]
fn another_goal_value_or_effort_keeps_the_date_of_a_finished_row() {
    let t = repo();
    let r = t.path();
    let table = |head: &str, line: &str, cell: &str| {
        format!("- [x] Cache the scan\n\n| Task |{head} Notes | Status |\n|---|{line}---|---|\n| Sell bread |{cell} fresh | done |\n")
    };
    commit(
        r,
        T0,
        &table("", "", "")
            .replace("[x]", "[ ]")
            .replace("done", "todo"),
        "a",
    );
    commit(r, T0 + DAY, &table("", "", ""), "tick");
    let marked = |goal: &str| {
        table(" Goal |", "---|", &format!(" {goal} |"))
            .replace("scan", &format!("scan (goal: {goal})"))
    };
    commit(r, T0 + 5 * DAY, &marked("G1"), "goal");
    commit(r, T0 + 9 * DAY, &marked("G2"), "another goal");
    let got = read(&scan(r), &activity(vec![]));
    assert_eq!(got.done.len(), 2);
    assert!(got.done.iter().all(|d| d.done_at == Some(T0 + DAY)));
}

#[test]
fn rows_that_differ_only_in_their_goal_are_ticked_apart() {
    let t = repo();
    let r = t.path();
    let list = |a: &str, b: &str| {
        format!("- [{a}] Write tests (goal: G1)\n- [{b}] Write tests (goal: G2)\n")
    };
    commit(r, T0, &list(" ", " "), "a");
    commit(r, T0 + DAY, &list(" ", "x"), "second");
    commit(r, T0 + 3 * DAY, &list("x", "x"), "first");
    let got = read(&scan(r), &activity(vec![]));
    let at = |goal: &str| {
        got.done
            .iter()
            .find(|d| d.text.contains(goal))
            .unwrap()
            .done_at
    };
    assert_eq!((at("G1"), at("G2")), (Some(T0 + 3 * DAY), Some(T0 + DAY)));
}

#[test]
fn a_row_for_another_goal_is_no_sign_that_this_one_was_ticked() {
    let role = parse::role_for("ROADMAP.md").unwrap();
    let read = |text: &str| parse::parse_markdown("ROADMAP.md", text, &role);
    let before = read("- [x] Write tests (goal: G1)\n- [ ] Write tests (goal: G2)\n");
    let row = read("- [x] Write tests (goal: G3)\n").remove(0);
    assert!(!ticked_in(&before, &row));
    assert!(ticked_in(&before[..1], &row));
}

#[test]
fn rows_whose_first_cells_are_alike_are_ticked_apart() {
    let t = repo();
    let r = t.path();
    let table = |a: &str, b: &str| {
        format!("| Priority | Value | Task | Status |\n|---|---|---|---|\n| P1 | high | Build the shed | {a} |\n| P1 | high | Paint the door | {b} |\n")
    };
    commit(r, T0, &table("todo", "todo"), "a");
    commit(r, T0 + DAY, &table("todo", "done"), "door");
    commit(r, T0 + 2 * DAY, &table("done", "done"), "shed");
    let got = read(&scan(r), &activity(vec![]));
    let at = |t: &str| {
        got.done
            .iter()
            .find(|d| d.text.contains(t))
            .unwrap()
            .done_at
    };
    assert_eq!(
        (at("door"), at("shed")),
        (Some(T0 + DAY), Some(T0 + 2 * DAY))
    );
}
