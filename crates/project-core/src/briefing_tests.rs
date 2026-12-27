use super::*;
use crate::landed::{Files, How, Landed, Review, Row};
use crate::manifest::Visibility;
use std::path::PathBuf;

const NOW: i64 = 1_773_100_800;
const DAY: i64 = 86_400;

pub(crate) fn row(n: u32, when: i64) -> Row {
    Row {
        sha: format!("{n:040x}"),
        url: None,
        title: format!("change {n}"),
        when: Some(when),
        commits: 1,
        how: How {
            kind: "pull",
            number: Some(n),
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
        shas: vec![format!("{n:040x}")],
        runs: vec![],
        checked_at: String::new(),
        merged_checks: "passed",
        after_known: true,
        unconfirmed: false,
    }
}

struct Fix {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    path: String,
}

fn fix() -> Fix {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app");
    std::fs::create_dir_all(dir.join(".github")).unwrap();
    Fix {
        data: tmp.path().join("data"),
        path: dir.to_string_lossy().into_owned(),
        _tmp: tmp,
    }
}

impl Fix {
    fn save(&self, rows: Vec<Row>, older: Option<String>, now: i64) {
        let project = Project {
            path: self.path.clone(),
            ..Default::default()
        };
        let page = Landed {
            github: "ok",
            notes: vec![],
            default_branch: Some("main".into()),
            visibility: Visibility::Private,
            rows,
            older,
            items_checked: true,
            answered_by: None,
            record: None,
        };
        let said = record::record_page(&self.data, &project, &page, None, now);
        assert_eq!(said.warning, None);
    }

    fn since(&self, days: i64, head: Option<u32>) -> Moved {
        let of = Of {
            path: self.path.clone(),
            head: head.map(|n| format!("{n:040x}")),
        };
        let mut all = moved(&self.data, &[of], NOW - days * DAY, NOW);
        assert_eq!(all.len(), 1);
        all.remove(0)
    }
}

#[test]
fn only_what_landed_in_the_period_is_listed_newest_first() {
    let f = fix();
    let mut bad = row(2, NOW - 2 * DAY);
    bad.checks = "failed";
    let rows = vec![row(3, NOW - DAY), bad, row(1, NOW - 9 * DAY)];
    f.save(rows, Some("a".repeat(40)), NOW - 3600);
    let m = f.since(7, Some(3));
    let titles: Vec<_> = m.changes.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["change 3", "change 2"]);
    assert_eq!((m.total, m.flagged), (2, 1));
    assert_eq!(m.read_to, Some(NOW - 3600));
    // also when the period holds none
    assert_eq!(f.since(0, None).newest, Some(NOW - DAY));
    assert!(m.whole && m.current);
    // before the oldest change on the page nothing was read
    assert!(!f.since(30, Some(3)).whole);
    // GitHub has a newer commit than the record
    assert!(!f.since(7, Some(4)).current);
    assert!(!f.since(7, None).current);
}

#[test]
fn a_project_that_was_never_read_says_so_and_nothing_is_written() {
    let f = fix();
    let m = f.since(7, Some(1));
    assert_eq!(
        (m.total, m.read_to, m.whole, m.error),
        (0, None, false, None)
    );
    assert!(!f.data.exists());
}

#[test]
fn the_list_is_cut_and_the_count_is_not() {
    let f = fix();
    let all = (1..=50).rev().map(|n| row(n, NOW - DAY + i64::from(n)));
    f.save(all.collect(), None, NOW);
    let m = f.since(7, Some(50));
    assert_eq!((m.changes.len(), m.total), (MOST, 50));
    // the chart needs the time of every one, newest first
    assert_eq!(m.times.len(), 50);
    assert!(m.times.is_sorted_by(|a, b| a >= b));
}

#[test]
fn a_change_that_passed_a_spot_check_needs_no_look() {
    let f = fix();
    let mut bad = row(1, NOW - DAY);
    bad.checks = "failed";
    f.save(vec![bad], None, NOW);
    let project = Project {
        path: f.path.clone(),
        ..Default::default()
    };
    crate::spot::set(&f.data, &project, true, 0, Some(30), NOW).unwrap();
    let sha = format!("{:040x}", 1);
    for (verdict, flagged) in [("pass", 0), ("fail", 1)] {
        let queue = crate::spot::review(&f.data, &project, NOW).unwrap();
        let shown: Vec<String> = queue
            .queue
            .iter()
            .chain(&queue.done)
            .flat_map(|p| p.flags.clone())
            .map(|f| f.to_string())
            .collect();
        crate::spot::decide(&f.data, &project, &sha, verdict, "", &shown, NOW).unwrap();
        let m = f.since(7, None);
        assert_eq!(m.changes[0].verdict.as_deref(), Some(verdict));
        assert_eq!(m.flagged, flagged);
    }
}
