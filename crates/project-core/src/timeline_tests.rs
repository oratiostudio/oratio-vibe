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
