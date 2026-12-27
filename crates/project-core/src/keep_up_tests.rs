use super::*;
use crate::landed::{Files, How, Review, Row};
use crate::manifest::Visibility;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

const NOW: i64 = 1_773_100_800;
const HOUR: i64 = 3_600;

fn oid(n: i64) -> String {
    format!("{n:040x}")
}

/// The change that landed `n` hours after the first.
fn row(n: i64) -> Row {
    Row {
        sha: oid(n),
        url: None,
        title: format!("change {n}"),
        when: Some(NOW + n * HOUR),
        commits: 1,
        how: How {
            kind: "pull",
            number: Some(n as u32 + 1),
            base: None,
        },
        agents: vec![],
        models: vec![],
        bot: None,
        merged_by: "same",
        checks: "passed",
        failed_after_merge: false,
        cancelled_after_merge: false,
        review: Review {
            people: "none",
            bots: "none",
            people_earlier: false,
            bots_earlier: false,
        },
        items: vec![],
        files: Files {
            state: "notChecked",
            flags: vec![],
            note: None,
        },
        attention: vec![],
        shas: vec![oid(n)],
        runs: vec![],
        checked_at: oid(n),
        merged_checks: "passed",
        after_known: true,
        unconfirmed: false,
    }
}

/// A repository on GitHub whose list gives four changes a page.
struct Hub {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    project: Project,
    /// The newest change.
    top: Cell<i64>,
    /// How the newest one's checks stand, and what GitHub's answer is like.
    checks: Cell<&'static str>,
    github: Cell<&'static str>,
    /// The changes after the first four are old commits pushed straight to the branch.
    pushed: Cell<bool>,
    /// Pages it answers before it fails.
    answers: Cell<usize>,
    asked: RefCell<Vec<Option<String>>>,
    go: std::sync::atomic::AtomicBool,
}

fn hub() -> Hub {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app");
    std::fs::create_dir_all(dir.join(".github")).unwrap();
    Hub {
        data: tmp.path().join("data"),
        project: Project {
            path: dir.to_string_lossy().into_owned(),
            name: "app".into(),
            ..Project::default()
        },
        _tmp: tmp,
        top: Cell::new(3),
        checks: Cell::new("passed"),
        github: Cell::new("ok"),
        pushed: Cell::new(false),
        answers: Cell::new(usize::MAX),
        asked: RefCell::default(),
        go: true.into(),
    }
}

impl Hub {
    fn page(&self, from: Option<&str>) -> Result<Landed, String> {
        self.asked.borrow_mut().push(from.map(String::from));
        if self.asked.borrow().len() > self.answers.get() {
            return Err("the network went away".into());
        }
        let top = from.map_or(self.top.get(), |f| i64::from_str_radix(f, 16).unwrap());
        let last = (top - 3).max(0);
        let mut rows: Vec<Row> = (last..=top).rev().map(row).collect();
        if self.pushed.get() {
            for r in rows.iter_mut().filter(|r| r.when > Some(NOW + 3 * HOUR)) {
                r.when = Some(NOW - 9 * HOUR);
                r.how.kind = "direct";
                r.how.number = None;
            }
        }
        if from.is_none() {
            rows[0].merged_checks = self.checks.get();
            rows[0].failed_after_merge = self.checks.get() == "failed";
            rows[0].after_known = self.checks.get() != "pending";
        }
        let answered = matches!(self.github.get(), "ok" | "partial");
        Ok(Landed {
            github: self.github.get(),
            notes: if answered { vec![] } else { vec!["no"] },
            default_branch: Some("main".into()),
            visibility: Visibility::Private,
            rows,
            older: (last > 0).then(|| oid(last - 1)),
            items_checked: true,
            answered_by: None,
            record: None,
        })
    }

    /// How it went, and how many pages were read for it.
    fn keep(&self, ended: bool) -> (Result<Kept, String>, usize) {
        self.keep_with(match (ended, self.checks.get()) {
            (false, _) => CheckState::Pending,
            (_, "failed") => CheckState::Failed,
            (_, "none") => CheckState::NoChecks,
            _ => CheckState::Passed,
        })
    }

    fn keep_with(&self, checks: CheckState) -> (Result<Kept, String>, usize) {
        self.asked.borrow_mut().clear();
        let head = Head {
            sha: oid(self.top.get()),
            checks,
        };
        let go = self.go.load(std::sync::atomic::Ordering::SeqCst);
        let ask = Ask {
            project: &self.project,
            data_dir: &self.data,
            head: &head,
            go: &move || go,
        };
        let now = || NOW + self.top.get() * HOUR + 60;
        let done = keep_up_with(&ask, &|from| self.page(from), &now);
        (done, self.asked.borrow().len())
    }

    fn log(&self) -> Log {
        record::log_of(&self.data, &self.project).unwrap()
    }

    fn saved(&self) -> usize {
        record::entries(&self.log()).0.len()
    }
}

#[test]
fn a_new_record_begins_with_the_newest_page() {
    let h = hub();
    h.top.set(20);
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    assert_eq!(h.saved(), 4);
}

#[test]
fn a_head_that_is_recorded_asks_nothing() {
    let h = hub();
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
    h.top.set(4);
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    assert_eq!(h.saved(), 5);
}

#[test]
fn what_landed_over_several_pages_is_read_until_it_joins_the_record() {
    let h = hub();
    h.keep(true).0.unwrap();
    h.top.set(14);
    let (done, pages) = h.keep(true);
    assert_eq!(done, Ok(Kept::Saved));
    assert!((3..=4).contains(&pages), "{pages}");
    assert_eq!(h.saved(), 15);
    assert_eq!(record::coverage(&h.log(), true, NOW + 99 * HOUR).len(), 1);
}

#[test]
fn a_very_long_absence_ends_at_the_limit_and_leaves_a_gap_in_the_record() {
    let h = hub();
    h.keep(true).0.unwrap();
    h.top.set(200);
    assert_eq!(h.keep(true), (Ok(Kept::Saved), MOST_PAGES));
    assert_eq!(record::coverage(&h.log(), true, NOW + 999 * HOUR).len(), 2);
    // not begun again for the same head
    assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
}

#[test]
fn the_end_of_the_checks_is_saved_too() {
    let h = hub();
    h.checks.set("pending");
    h.keep(false).0.unwrap();
    assert_eq!(h.keep(false), (Ok(Kept::Known), 0));
    h.checks.set("passed");
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    let last = record::entries(&h.log()).0.pop().unwrap();
    assert_eq!(last.facts.failed_after_merge, Some(false));
    assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
}

#[test]
fn without_github_nothing_is_saved_and_the_reason_is_given() {
    let h = hub();
    h.github.set("rateLimited");
    assert_eq!(h.keep(true), (Err("no".into()), 1));
    assert_eq!(h.saved(), 0);
}

#[test]
fn a_page_answered_in_part_joins_at_a_change_that_is_known() {
    let h = hub();
    h.keep(true).0.unwrap();
    h.github.set("partial");
    h.top.set(5);
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    assert_eq!(h.saved(), 6);
}

#[test]
fn a_read_that_is_told_to_stop_saves_nothing_more() {
    let h = hub();
    h.go.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(h.keep(true).0, Ok(Kept::Stopped));
    assert_eq!(h.saved(), 0);
    assert!(!h.data.join("record").exists());
}

#[test]
fn a_catch_up_that_was_broken_off_is_finished_the_next_time() {
    for github in ["ok", "partial"] {
        let h = hub();
        h.keep(true).0.unwrap();
        h.top.set(14);
        h.github.set(github);
        h.answers.set(1);
        assert!(h.keep(true).0.is_err());
        assert_eq!(h.saved(), 8);
        h.answers.set(usize::MAX);
        assert_eq!(h.keep(true).0, Ok(Kept::Saved));
        assert_eq!(h.saved(), 15, "{github}");
        assert!(!h.asked.borrow().contains(&None));
        assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
    }
}

#[test]
fn many_old_commits_pushed_at_once_are_all_saved() {
    let h = hub();
    h.keep(true).0.unwrap();
    // made long before the last read, and without a pull request
    h.pushed.set(true);
    h.top.set(14);
    assert_eq!(h.keep(true).0, Ok(Kept::Saved));
    assert_eq!(h.saved(), 15);
}

#[test]
fn checks_that_pass_after_none_were_listed_are_saved() {
    let h = hub();
    h.checks.set("none");
    h.keep(true).0.unwrap();
    h.checks.set("passed");
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
}

#[test]
fn checks_listed_after_the_first_look_are_saved() {
    let h = hub();
    h.checks.set("none");
    h.keep(true).0.unwrap();
    assert_eq!(h.keep(false), (Ok(Kept::Known), 0));
    h.checks.set("failed");
    assert_eq!(h.keep(true), (Ok(Kept::Saved), 1));
    let last = record::entries(&h.log()).0.pop().unwrap();
    assert_eq!(last.facts.failed_after_merge, Some(true));
    assert_eq!(h.keep(true), (Ok(Kept::Known), 0));
    // run again and green: the record keeps the failure
    assert_eq!(h.keep_with(CheckState::Passed), (Ok(Kept::Known), 0));
}
