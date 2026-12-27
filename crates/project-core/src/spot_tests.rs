use super::*;
use crate::audit::{self, Range};
use crate::export::Format;
use crate::handoff::iso_utc;
use crate::landed::{Files, How, Landed, Review as Reviews, Row};
use crate::manifest::Visibility;
use crate::pull_view::Flag;
use std::fs;
use std::path::PathBuf;

/// 2026-03-10T00:00:00Z
const NOW: i64 = 1_773_100_800;
const HOUR: i64 = 3_600;

/// A commit id whose sampling number is `n`.
fn oid(n: u32) -> String {
    format!("{n:08x}{:032x}", 7)
}

fn row(n: u32, when: i64) -> Row {
    Row {
        sha: oid(n),
        url: None,
        title: format!("Secret title {n}"),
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
        review: Reviews {
            people: "none",
            bots: "none",
            people_earlier: false,
            bots_earlier: false,
        },
        items: vec![],
        files: Files {
            state: "checked",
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

struct Fix {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    project: Project,
}

fn fix() -> Fix {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("My App");
    fs::create_dir_all(dir.join(".github")).unwrap();
    Fix {
        data: tmp.path().join("data"),
        project: Project {
            path: dir.to_string_lossy().into_owned(),
            name: "My App".into(),
            ..Project::default()
        },
        _tmp: tmp,
    }
}

impl Fix {
    fn save_page(&self, rows: Vec<Row>, older: Option<String>, now: i64) {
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
        let s = record::record_page(&self.data, &self.project, &page, None, now);
        assert_eq!(s.warning, None);
    }
    fn save(&self, rows: Vec<Row>, now: i64) {
        self.save_page(rows, None, now);
    }
    fn set(&self, on: bool, rate: u8, now: i64) -> Review {
        set(&self.data, &self.project, on, rate, None, now).unwrap()
    }
    fn review(&self) -> Review {
        review(&self.data, &self.project, NOW + 100 * HOUR).unwrap()
    }
    fn decide(&self, n: u32, verdict: &str, note: &str, now: i64) -> Result<Review, String> {
        let seen: Vec<String> = self
            .review()
            .queue
            .iter()
            .filter(|p| p.change.facts.sha == oid(n))
            .flat_map(|p| p.flags.clone())
            .collect();
        decide(
            &self.data,
            &self.project,
            &oid(n),
            verdict,
            note,
            &seen,
            now,
        )
    }
    fn text(&self) -> String {
        fs::read_to_string(record::record_file(&self.data, &self.project)).unwrap()
    }
    fn export(&self, format: Format, open: bool) -> String {
        let range = Range {
            time_zone: "UTC".into(),
            ..Range::default()
        };
        let now = NOW + 100 * HOUR;
        let e = audit::export(&self.data, &self.project, format, &range, open, "9", now).unwrap();
        fs::read_to_string(e.path).unwrap()
    }
}

fn why(picks: &[Pick]) -> Vec<(String, &'static str)> {
    picks
        .iter()
        .map(|p| (p.change.facts.sha.clone(), p.why))
        .collect()
}

#[test]
fn the_same_commit_always_gives_the_same_pick_and_the_share_is_the_rate() {
    for rate in [0, 10, 25, 100] {
        let picked = (0..10_000).filter(|n| sampled(&oid(*n), rate)).count();
        assert_eq!(picked, usize::from(rate) * 100);
    }
    // a higher rate only adds
    assert!((0..1000).all(|n| !sampled(&oid(n), 10) || sampled(&oid(n), 25)));
    assert!(sampled("not a commit id", 0) && sampled("", 0) && sampled("é1234567", 0));
}

#[test]
fn every_flagged_change_is_queued_whatever_the_rate_and_unknown_is_not_fine() {
    let f = fix();
    let r = f.review();
    assert_eq!((r.on, r.rate, r.since), (false, 10, None));
    f.set(true, 0, NOW);
    let at = NOW + HOUR;
    let with = |n: u32, change: fn(&mut Row)| {
        let mut r = row(n, at + i64::from(n));
        change(&mut r);
        r
    };
    f.save(
        vec![
            with(9, |r| r.checks = "unknown"),
            with(8, |r| r.files.state = "notChecked"),
            with(7, |_| {}),
            with(6, |r| {
                r.files.flags = vec![Flag {
                    kind: "skipped-test",
                    path: "secret.rs".into(),
                }]
            }),
            with(5, |r| r.checks = "none"),
            with(4, |r| r.failed_after_merge = true),
            with(3, |r| r.checks = "cancelled"),
            with(2, |r| r.checks = "failed"),
            with(1, |r| {
                r.how = How {
                    kind: "direct",
                    number: None,
                    base: None,
                }
            }),
        ],
        NOW + 2 * HOUR,
    );
    let r = f.review();
    assert_eq!(
        why(&r.queue),
        [
            (oid(9), "unclear"),
            (oid(8), "unclear"),
            (oid(6), "flagged"),
            (oid(5), "flagged"),
            (oid(4), "flagged"),
            (oid(3), "flagged"),
            (oid(2), "flagged"),
            (oid(1), "flagged"),
        ]
    );
    assert_eq!(r.queue[0].unknown, ["checks"]);
    assert_eq!(r.queue[1].unknown, ["files"]);
    assert_eq!(r.queue[2].flags, ["skipped-test"]);
    assert_eq!((r.not_picked, r.passed, r.failed), (1, 0, 0));
}

#[test]
fn only_what_landed_while_they_were_on_is_queued_at_the_rate_then_in_force() {
    let f = fix();
    f.set(true, 10, NOW);
    let before = f.text();
    f.set(true, 10, NOW + 1);
    assert_eq!(f.text(), before, "the same setting is not written twice");
    f.set(true, 50, NOW + 10 * HOUR);
    f.set(false, 50, NOW + 20 * HOUR);
    let r = f.set(true, 0, NOW + 30 * HOUR);
    assert_eq!(r.since, Some(iso_utc(NOW + 30 * HOUR)));
    f.save(
        vec![
            row(105, NOW + 31 * HOUR), // on again at 0%
            row(104, NOW + 21 * HOUR), // off
            row(140, NOW + 11 * HOUR), // 50%
            row(130, NOW + HOUR),      // 10%
            row(109, NOW + HOUR - 1),  // 10%
            row(101, NOW - 1),         // before
        ],
        NOW + 32 * HOUR,
    );
    let r = f.review();
    assert_eq!(why(&r.queue), [(oid(140), "sample"), (oid(109), "sample")]);
    assert_eq!(r.not_picked, 2);
    assert!(set(&f.data, &f.project, true, 101, None, NOW).is_err());
}

#[test]
fn a_verdict_is_only_ever_added_and_the_last_one_stands() {
    let f = fix();
    f.set(true, 10, NOW);
    f.save(vec![row(1, NOW + HOUR), row(50, NOW + 9)], NOW + 2 * HOUR);
    let before = f.text();
    let r = f
        .decide(
            1,
            "pass",
            "  tried it\r\nfine\u{202e}\u{7} ",
            NOW + 3 * HOUR,
        )
        .unwrap();
    assert_eq!((r.queue.len(), r.passed, r.failed), (0, 1, 0));
    let said = &r.done[0].change.verdicts[0];
    assert_eq!(said.at, iso_utc(NOW + 3 * HOUR));
    assert_eq!(said.verdict.note, "tried it\nfine??");
    assert_eq!(
        (said.verdict.rate, said.verdict.why.as_str()),
        (10, "sample")
    );
    let middle = f.text();
    assert!(middle.starts_with(&before));
    let r = f.decide(1, "fail", "", NOW + 4 * HOUR).unwrap();
    assert!(f.text().starts_with(&middle), "the first verdict is kept");
    assert_eq!((r.passed, r.failed), (0, 1));
    assert_eq!(r.done[0].change.verdicts.len(), 2);
    // switching off keeps what was said
    assert_eq!(f.set(false, 10, NOW + 5 * HOUR).failed, 1);

    let long = "x".repeat(MAX_NOTE + 1);
    for (n, verdict, note) in [
        (50, "pass", ""),
        (77, "pass", ""),
        (1, "maybe", ""),
        (1, "pass", &*long),
    ] {
        assert!(f.decide(n, verdict, note, NOW).is_err(), "{n} {verdict}");
    }
}

#[test]
fn a_flag_that_appears_later_brings_a_passed_change_back_and_is_not_passed_unseen() {
    let f = fix();
    f.set(true, 10, NOW);
    let mut r = row(1, NOW + HOUR);
    r.files.state = "notChecked";
    f.save(vec![r.clone()], NOW + 2 * HOUR);
    let after = f.decide(1, "pass", "", NOW + 3 * HOUR).unwrap();
    assert_eq!(after.done[0].change.verdicts[0].verdict.unknown, ["files"]);
    // the files turn out clean: the verdict stands
    r.files.state = "checked";
    f.save(vec![r.clone()], NOW + 4 * HOUR);
    assert!(f.review().queue.is_empty());
    r.failed_after_merge = true;
    f.save(vec![r], NOW + 5 * HOUR);
    let again = f.review();
    assert_eq!(why(&again.queue), [(oid(1), "flagged")]);
    assert_eq!(again.passed, 0);
    let unseen = decide(
        &f.data,
        &f.project,
        &oid(1),
        "pass",
        "",
        &[],
        NOW + 6 * HOUR,
    );
    assert!(unseen.unwrap_err().contains("new flag"));
    let r = f.decide(1, "pass", "", NOW + 6 * HOUR).unwrap();
    assert_eq!((r.queue.len(), r.passed), (0, 1));
}

#[test]
fn a_verdict_survives_what_is_learned_later() {
    let f = fix();
    f.set(true, 10, NOW);
    let mut r = row(50, NOW + HOUR);
    r.files.state = "notChecked";
    f.save(vec![r.clone()], NOW + 2 * HOUR);
    f.decide(50, "fail", "broken", NOW + 3 * HOUR).unwrap();
    // now fully read, unflagged and outside the sample
    r.files.state = "checked";
    f.save(vec![r], NOW + 4 * HOUR);
    let r = f.review();
    assert_eq!((r.failed, r.not_picked, r.done[0].why), (1, 0, "decided"));
}

#[test]
fn a_period_that_was_never_read_is_said() {
    let f = fix();
    f.set(true, 10, NOW);
    assert!(f.review().unread.is_empty());
    let older = || Some("older".to_string());
    f.save_page(vec![row(50, NOW - HOUR)], older(), NOW + HOUR);
    assert!(f.review().unread.is_empty());
    f.save_page(vec![row(60, NOW + 30 * HOUR)], older(), NOW + 40 * HOUR);
    assert_eq!(
        f.review().unread,
        [Unread {
            from: NOW + HOUR,
            to: NOW + 30 * HOUR
        }]
    );
    // off in between: nothing was to be queued then
    let f = fix();
    f.set(true, 10, NOW);
    f.save_page(vec![row(50, NOW - HOUR)], older(), NOW + HOUR);
    f.set(false, 10, NOW + HOUR);
    f.save_page(vec![row(60, NOW + 30 * HOUR)], older(), NOW + 40 * HOUR);
    assert!(f.review().unread.is_empty());
}

#[test]
fn a_damaged_setting_or_verdict_is_counted_and_not_believed() {
    let f = fix();
    f.set(true, 10, NOW);
    f.save(vec![row(1, NOW + HOUR)], NOW + 2 * HOUR);
    let path = record::record_file(&f.data, &f.project);
    let mut text = f.text();
    let line = |kind: &str, data: String| {
        format!("{{\"v\":1,\"seq\":90,\"at\":\"2026-03-10T03:00:00Z\",\"kind\":\"{kind}\",\"data\":{data}}}\n")
    };
    text.push_str(&line("spotChecks", "{\"on\":false,\"rate\":200}".into()));
    text.push_str(&line(
        "verdict",
        format!(
            "{{\"sha\":\"{}\",\"verdict\":\"great\",\"rate\":1,\"why\":\"sample\"}}",
            oid(1)
        ),
    ));
    fs::write(path, text).unwrap();
    let r = f.review();
    assert_eq!((r.on, r.queue.len(), r.status.damaged), (true, 1, 2));
}

#[test]
fn an_export_lists_verdicts_and_what_still_waits_and_withholds_notes() {
    let f = fix();
    f.save(vec![row(2, NOW - HOUR)], NOW);
    let none = f.export(Format::Markdown, true);
    assert!(
        none.contains("Spot checks were never switched on"),
        "{none}"
    );

    f.set(true, 10, NOW);
    let mut flagged = row(50, NOW + HOUR);
    flagged.checks = "failed";
    f.save(vec![row(1, NOW + 2 * HOUR), flagged], NOW + 3 * HOUR);
    f.decide(50, "pass", "first look", NOW + 4 * HOUR).unwrap();
    f.decide(50, "fail", "llama\nbroke", NOW + 5 * HOUR)
        .unwrap_err();
    let seen = vec!["checksFailed".to_string()];
    decide(
        &f.data,
        &f.project,
        &oid(50),
        "fail",
        "llama\nbroke",
        &seen,
        NOW + 5 * HOUR,
    )
    .unwrap();
    for format in [Format::Markdown, Format::Csv] {
        let open = f.export(format, true);
        for want in [
            "every flagged change and 10% of the rest",
            "passed (a later verdict replaces this one)",
            "failed; flags: checks failed; note: llama broke",
            "waiting for a spot check: in the sample",
            "not that it is correct",
        ] {
            assert!(open.contains(want), "{want}: {open}");
        }
        let shut = f.export(format, false);
        assert!(!shut.contains("llama") && !shut.contains("first look"));
        assert!(shut.contains(crate::share::WITHHELD));
    }
}

#[test]
fn a_check_on_the_merged_commit_that_is_open_is_not_fine() {
    let f = fix();
    f.set(true, 0, NOW);
    let after = |n: u32, state: &'static str| {
        let mut r = row(n, NOW + HOUR);
        r.merged_checks = state;
        r.after_known = state != "unknown";
        r.failed_after_merge = state == "failed";
        r
    };
    let see = |state, now| {
        f.save(vec![after(1, state)], now);
        let r = f.review();
        (
            r.queue.first().map(|p| (p.why, p.unknown.clone())),
            r.not_picked,
        )
    };
    let unclear = |what| (Some(("unclear", vec![what])), 0);
    assert_eq!(see("unknown", NOW + 2 * HOUR), unclear("after"));
    assert_eq!(see("pending", NOW + 3 * HOUR), unclear("afterPending"));
    assert_eq!(see("unknown", NOW + 4 * HOUR), unclear("afterPending"));
    assert!(f
        .export(Format::Markdown, true)
        .contains("checks on the merged commit"));
    assert_eq!(see("passed", NOW + 5 * HOUR), (None, 1));
    // a run started again, or a page that was not read in full, takes nothing back
    let text = f.text();
    assert_eq!(see("pending", NOW + 6 * HOUR), (None, 1));
    assert_eq!(see("unknown", NOW + 6 * HOUR), (None, 1));
    assert_eq!(f.text(), text);
    assert_eq!(
        see("failed", NOW + 7 * HOUR),
        (Some(("flagged", vec![])), 0)
    );
    // no checks on the merged commit is an answer
    f.save(vec![after(2, "none")], NOW + 8 * HOUR);
    assert_eq!(f.review().not_picked, 1);
}

#[test]
fn a_verdict_on_a_commit_goes_with_the_change_it_turns_out_to_be_part_of() {
    let f = fix();
    f.set(true, 0, NOW);
    let alone = |n: u32| {
        let mut r = row(n, NOW + HOUR + i64::from(n));
        r.how.kind = "unknown";
        r.how.number = None;
        r.checks = "unknown";
        r.after_known = false;
        r.files.state = "notChecked";
        r
    };
    f.save(vec![alone(3), alone(2), alone(1)], NOW + 2 * HOUR);
    f.decide(1, "fail", "broken", NOW + 3 * HOUR).unwrap();
    f.decide(3, "pass", "", NOW + 4 * HOUR).unwrap();
    let mut whole = row(3, NOW + HOUR + 3);
    whole.shas = vec![oid(3), oid(2), oid(1)];
    whole.commits = 3;
    f.save(vec![whole.clone()], NOW + 5 * HOUR);
    let r = f.review();
    assert_eq!(why(&r.queue), [(oid(3), "regrouped")]);
    let said: Vec<&str> = r.queue[0]
        .change
        .verdicts
        .iter()
        .map(|v| v.verdict.verdict.as_str())
        .collect();
    assert_eq!(said, ["fail", "pass"]);
    assert_eq!((r.done.len(), r.not_picked), (0, 0));
    let md = f.export(Format::Markdown, true);
    assert!(md.contains("part of it was checked before"), "{md}");
    assert_eq!(md.matches("note: broken").count(), 1, "{md}");
    let r = f.decide(3, "pass", "", NOW + 6 * HOUR).unwrap();
    assert_eq!((r.queue.len(), r.passed, r.failed), (0, 1, 0));
    assert_eq!(r.done[0].change.verdicts.len(), 3);
    // the flags it had when the whole was passed still count
    whole.failed_after_merge = true;
    whole.merged_checks = "failed";
    f.save(vec![whole], NOW + 7 * HOUR);
    assert_eq!(why(&f.review().queue), [(oid(3), "flagged")]);
}

#[test]
fn earlier_changes_can_be_asked_for_and_move_no_pick_already_made() {
    let f = fix();
    let day = 24 * HOUR;
    let back = |rate, days, now| set(&f.data, &f.project, true, rate, Some(days), now);
    f.set(true, 10, NOW);
    f.set(false, 10, NOW + 2 * day);
    f.save(
        vec![
            row(130, NOW + 3 * day), // off then: 50% reaches it
            row(140, NOW + day),     // 10% was in force: stays unpicked
            row(120, NOW - day),     // before it was ever on
            row(110, NOW - 9 * day), // too long ago
        ],
        NOW + 4 * day,
    );
    let r = f.set(true, 50, NOW + 4 * day);
    assert_eq!((r.queue.len(), r.from), (0, None));
    assert_eq!(r.last_landed, Some(NOW + 3 * day));
    let r = back(50, 9, NOW + 4 * day).unwrap();
    assert_eq!(why(&r.queue), [(oid(130), "sample"), (oid(120), "sample")]);
    assert_eq!(r.from, Some(NOW - 5 * day));
    // still on since the day it was switched on, and a new rate later changes neither
    let r = f.set(true, 0, NOW + 5 * day);
    assert_eq!(r.since, Some(iso_utc(NOW + 4 * day)));
    assert_eq!((r.queue.len(), r.from), (2, Some(NOW - 5 * day)));
    assert!(f
        .export(Format::Markdown, true)
        .contains("50% of the rest, also for what landed from 2026-03-05T00:00:00Z"));
    assert_eq!(f.set(false, 0, NOW + 6 * day).from, None);
    for (rate, days) in [(10, 0), (10, 366), (101, 30)] {
        assert!(back(rate, days, NOW).is_err());
    }
    assert!(set(&f.data, &f.project, false, 10, Some(30), NOW).is_err());
}

#[test]
fn earlier_days_that_were_not_read_are_said_once() {
    let f = fix();
    let day = 24 * HOUR;
    f.save_page(vec![row(50, NOW - 2 * day)], Some("older".into()), NOW);
    f.set(true, 10, NOW);
    set(&f.data, &f.project, true, 10, Some(30), NOW + HOUR).unwrap();
    set(&f.data, &f.project, true, 10, Some(30), NOW + HOUR).unwrap();
    assert_eq!(
        f.review().unread,
        [Unread {
            from: NOW + HOUR - 30 * day,
            to: NOW - 2 * day
        }]
    );
}
