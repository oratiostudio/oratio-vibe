use super::*;
use crate::audit::{self, Range, WHAT_IT_IS};
use crate::export::Format;
use crate::handoff::{ApprovedItem, HeldItem, Limits};
use crate::landed::{How, Review, NO_DEFAULT};
use crate::manifest::Visibility;
use crate::pull_view::Flag;
use std::process::Command;

/// 2026-03-10T00:00:00Z
const NOW: i64 = 1_773_100_800;
const DAY: i64 = 86_400;

fn oid(n: u32) -> String {
    format!("{n:040x}")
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

/// The row as git alone gives it.
fn local_row(n: u32, when: i64) -> Row {
    let mut r = row(n, when);
    r.title = format!("commit subject {n}");
    r.how = How {
        kind: "unknown",
        number: None,
        base: None,
    };
    r.merged_by = "unknown";
    r.checks = "unknown";
    r.review = Review {
        people: "unknown",
        bots: "unknown",
        people_earlier: false,
        bots_earlier: false,
    };
    r.after_known = false;
    r
}

fn landed(rows: Vec<Row>, github: &'static str, older: Option<String>) -> Landed {
    Landed {
        github,
        notes: vec![],
        default_branch: Some("main".into()),
        visibility: Visibility::Private,
        rows,
        older,
        items_checked: true,
        answered_by: None,
        record: None,
    }
}

fn ok(rows: Vec<Row>) -> Landed {
    landed(rows, "ok", None)
}

/// A temporary data folder and project folder.
struct Fix {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    project: Project,
}

fn project(path: &Path) -> Project {
    Project {
        path: path.to_string_lossy().into_owned(),
        name: "My App".into(),
        ..Project::default()
    }
}

fn fix() -> Fix {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("My App");
    fs::create_dir_all(dir.join(".github")).unwrap();
    Fix {
        data: tmp.path().join("data"),
        project: project(&dir),
        _tmp: tmp,
    }
}

impl Fix {
    fn save(&self, l: &Landed, now: i64) -> Status {
        record_page(&self.data, &self.project, l, None, now)
    }
    fn file(&self) -> PathBuf {
        record_file(&self.data, &self.project)
    }
    fn text(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }
    fn log(&self) -> Log {
        load(&self.file(), MAX_BYTES).unwrap()
    }
    fn kinds(&self) -> Vec<String> {
        self.log().events.into_iter().map(|e| e.kind).collect()
    }
    fn changes(&self) -> Vec<Change> {
        entries(&self.log()).0
    }
    fn export(
        &self,
        format: Format,
        range: &Range,
        open: bool,
        now: i64,
    ) -> (String, audit::Exported) {
        let e =
            audit::export(&self.data, &self.project, format, range, open, "9.9.9", now).unwrap();
        (fs::read_to_string(&e.path).unwrap(), e)
    }
}

fn everything() -> Range {
    Range {
        time_zone: "Europe/Lisbon".into(),
        ..Range::default()
    }
}

fn days(from: &str, to: &str) -> Range {
    let secs = |d: &str| parse_iso(&format!("{d}T00:00:00Z")).unwrap();
    Range {
        from_day: Some(from.into()),
        to_day: Some(to.into()),
        from_secs: Some(secs(from)),
        to_secs: Some(secs(to) + DAY),
        time_zone: "UTC".into(),
    }
}

#[test]
fn reading_twice_adds_nothing_and_a_change_adds_a_line_and_keeps_the_old_one() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    r.checks = "pending";
    let s = f.save(&ok(vec![r.clone()]), NOW);
    assert_eq!((s.changes, s.warning), (1, None));
    assert_eq!(f.kinds(), ["landed", "read"]);
    let before = f.text();
    f.save(&ok(vec![r.clone()]), NOW + 60);
    assert_eq!(f.text(), before, "nothing new, nothing written");

    r.checks = "passed";
    r.review.people = "approved";
    f.save(&ok(vec![r]), NOW + 120);
    let after = f.text();
    assert!(after.starts_with(&before), "earlier lines are untouched");
    assert_eq!(f.kinds(), ["landed", "read", "changed"]);
    let line = &f.log().events[2];
    assert_eq!(line.seq, 3);
    assert_eq!(
        line.data["changes"],
        json!({
            "checks": { "old": "pending", "new": "passed" },
            "reviewPeople": { "old": "none", "new": "approved" },
        })
    );
    let c = &f.changes()[0];
    assert_eq!(
        (c.facts.checks.as_str(), c.corrections.len()),
        ("passed", 1)
    );
    let (md, _) = f.export(Format::Markdown, &everything(), true, NOW + 130);
    assert!(
        md.contains("checks: not finished -> passed; people's review: no review -> approved"),
        "{md}"
    );
}

#[test]
fn unknown_becoming_known_is_a_change_and_known_becoming_unknown_is_not() {
    let f = fix();
    let offline = landed(vec![local_row(1, NOW - DAY)], "off", None);
    f.save(&offline, NOW);
    f.save(&ok(vec![row(1, NOW - DAY + 5)]), NOW + 60);
    let c = f.changes().remove(0);
    assert_eq!(
        (
            c.facts.how.kind.as_str(),
            c.facts.checks.as_str(),
            c.facts.title.as_str()
        ),
        ("pull", "passed", "Secret title 1")
    );
    assert_eq!(c.corrections[0].changes["how"]["old"]["kind"], "unknown");

    let before = f.text();
    // offline, rate limited, and a partial answer with everything unknown
    f.save(&offline, NOW + 90);
    f.save(
        &landed(vec![local_row(1, NOW - DAY)], "rateLimited", None),
        NOW + 100,
    );
    let mut partial = row(1, NOW - DAY + 5);
    partial.checks = "unknown";
    partial.merged_by = "unknown";
    partial.review = Review {
        people: "unknown",
        bots: "unknown",
        people_earlier: false,
        bots_earlier: false,
    };
    partial.after_known = false;
    f.save(&landed(vec![partial], "partial", None), NOW + 110);
    let changed: Vec<_> = f
        .log()
        .events
        .into_iter()
        .filter(|e| e.kind == "changed")
        .collect();
    assert_eq!(changed.len(), 1, "{}", f.text());
    assert!(f.text().starts_with(&before));
    assert_eq!(f.changes()[0].facts.checks, "passed");
}

#[test]
fn a_failure_whose_conclusions_were_not_read_does_not_replace_cancelled() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    r.checks = "cancelled";
    f.save(&ok(vec![r.clone()]), NOW);
    assert_eq!(f.changes()[0].attention, ["checksCancelled"]);
    r.checks = "failed";
    r.unconfirmed = true;
    r.after_known = false;
    f.save(&ok(vec![r.clone()]), NOW + 1);
    assert_eq!(f.changes()[0].facts.checks, "cancelled");
    r.unconfirmed = false;
    f.save(&ok(vec![r]), NOW + 2);
    assert_eq!(f.changes()[0].facts.checks, "failed");
}

#[test]
fn commits_recorded_alone_and_later_grouped_are_marked_and_never_added_again() {
    let f = fix();
    // git alone lists the three commits of a rebase merge
    let alone = landed(
        vec![
            local_row(3, NOW - DAY),
            local_row(2, NOW - DAY),
            local_row(1, NOW - DAY),
        ],
        "off",
        None,
    );
    f.save(&alone, NOW);
    let mut group = row(3, NOW - DAY);
    group.commits = 3;
    group.shas = vec![oid(3), oid(2), oid(1)];
    let s = f.save(&ok(vec![group]), NOW + 1);
    assert_eq!(s.changes, 1);
    let parts: Vec<_> = f
        .changes()
        .into_iter()
        .filter_map(|c| c.facts.part_of)
        .collect();
    assert_eq!(parts, [oid(3), oid(3)]);
    let before = f.text();
    f.save(&alone, NOW + 2);
    assert_eq!(f.text(), before);
}

#[test]
fn files_read_later_are_added_once_as_counts_without_names() {
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let files = Files {
        state: "checked",
        flags: vec![Flag {
            kind: "check-file",
            path: ".github/workflows/private-name.yml".into(),
        }],
        note: None,
    };
    assert_eq!(
        record_files(&f.data, &f.project, &oid(1), &files, NOW),
        None
    );
    assert_eq!(
        record_files(&f.data, &f.project, &oid(1), &files, NOW),
        None
    );
    assert_eq!(f.kinds(), ["landed", "read", "changed"]);
    assert!(!f.text().contains("private-name"));
    let c = f.changes().remove(0);
    assert_eq!(c.attention, ["riskyFiles"]);
    // less than is known changes nothing, and nor does a row that was never recorded
    let less = Files {
        state: "partial",
        flags: vec![],
        note: None,
    };
    record_files(&f.data, &f.project, &oid(1), &less, NOW);
    record_files(&f.data, &f.project, &oid(99), &files, NOW);
    assert_eq!(f.kinds().len(), 3);
}

#[test]
fn writers_at_once_neither_interleave_nor_duplicate() {
    let f = fix();
    std::thread::scope(|s| {
        for t in 0..8 {
            let f = &f;
            s.spawn(move || {
                for n in 0..10 {
                    let shared = row(n, NOW - DAY);
                    let own = row(100 + t * 100 + n, NOW - DAY);
                    let st = f.save(&ok(vec![shared, own]), NOW);
                    assert_eq!(st.warning, None);
                }
            });
        }
    });
    let log = f.log();
    assert!(log.damaged.is_empty());
    let seqs: Vec<u64> = log.events.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());
    let landed = log.events.iter().filter(|e| e.kind == "landed").count();
    assert_eq!((landed, f.changes().len()), (90, 90));
}

#[test]
fn a_lock_held_by_another_window_is_waited_for() {
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let held = File::open(f.file().with_extension("lock")).unwrap();
    held.lock().unwrap();
    std::thread::scope(|s| {
        let writer = s.spawn(|| f.save(&ok(vec![row(2, NOW - DAY)]), NOW));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!writer.is_finished(), "it wrote while the lock was held");
        held.unlock().unwrap();
        assert_eq!(writer.join().unwrap().changes, 2);
    });
}

#[test]
fn a_torn_last_line_and_a_damaged_middle_line_are_kept_counted_and_reported() {
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let mut bytes = f.text().into_bytes();
    bytes.extend_from_slice(b"not json \xff\n");
    bytes.extend_from_slice(
        br#"{"v":1,"seq":9,"at":"2026-03-10T00:00:00Z","kind":"someday","data":{"x":1}}"#,
    );
    bytes.extend_from_slice(b"\n");
    bytes.extend_from_slice(br#"{"v":2,"seq":10,"at":"x","kind":"landed","data":{}}"#);
    bytes.extend_from_slice(b"\n");
    bytes.extend_from_slice(br#"{"v":1,"seq":11,"at":"x","kind":"landed","data":{"sha":""}}"#);
    bytes.extend_from_slice(b"\n{\"v\":1,\"seq\":12,\"at\":\"2026");
    fs::write(f.file(), &bytes).unwrap();

    let s = f.save(&ok(vec![row(2, NOW - DAY), row(1, NOW - DAY)]), NOW + 1);
    assert_eq!(s.warning, None);
    assert_eq!((s.changes, s.damaged, s.unknown_kinds), (2, 3, 2));
    assert_eq!(s.damaged_lines, [3, 6, 7]);
    let after = fs::read(f.file()).unwrap();
    assert!(after.starts_with(&bytes), "nothing was rewritten");
    assert_eq!(
        after[bytes.len()],
        b'\n',
        "the torn line keeps its own line"
    );
    // numbering goes on after the highest number seen
    assert_eq!(f.log().events.last().unwrap().seq, 12);

    let (md, e) = f.export(Format::Markdown, &everything(), true, NOW + 2);
    assert_eq!(e.damaged, 3);
    for want in [
        "Line 3 of the record is damaged",
        "Line 7 of the record",
        "2 lines are of a kind",
    ] {
        assert!(md.contains(want), "{want}: {md}");
    }
    let (csv, _) = f.export(Format::Csv, &everything(), true, NOW + 2);
    assert!(
        csv.contains("damaged,,,,,,,,,,,,Line 6 of the record"),
        "{csv}"
    );
}

#[test]
fn a_record_over_the_limit_is_said_and_nothing_is_added() {
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let before = f.text();
    let log = load(&f.file(), before.len() as u64 - 1).unwrap();
    assert!(log.truncated);
    assert!(log.damaged.is_empty(), "the cut line is not called damaged");
    let err = append(&f.file(), &log, &[("read", json!({}))], NOW).unwrap_err();
    assert!(err.contains("larger than the app reads"), "{err}");
    assert_eq!(f.text(), before);
    assert!(status_of(&f.file(), &log, None).warning.is_some());
}

#[test]
fn a_failure_to_record_is_a_warning() {
    let f = fix();
    fs::create_dir_all(&f.data).unwrap();
    fs::write(record_dir(&f.data), "in the way").unwrap();
    let s = f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    assert!(s.warning.unwrap().starts_with("Not saved to the record"));
    assert_eq!(s.changes, 0);
    assert!(page(&f.data, &f.project, 0, NOW).status.warning.is_some());
}

#[cfg(unix)]
#[test]
fn links_are_refused_and_the_files_are_for_the_owner_alone() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let f = fix();
    let elsewhere = f.data.join("elsewhere");
    fs::create_dir_all(record_dir(&f.data)).unwrap();
    fs::write(&elsewhere, "keep me").unwrap();
    for path in [f.file(), f.file().with_extension("lock")] {
        let _ = fs::remove_file(&path);
        symlink(&elsewhere, &path).unwrap();
        let s = f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
        assert!(s.warning.unwrap().contains("symlink"));
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "keep me");
        fs::remove_file(&path).unwrap();
    }
    // a dangling link must not create its target
    symlink(f.data.join("missing"), f.file()).unwrap();
    assert!(f.save(&ok(vec![row(1, NOW - DAY)]), NOW).warning.is_some());
    assert!(!f.data.join("missing").exists());

    fs::remove_dir_all(record_dir(&f.data)).unwrap();
    let other = f.data.join("other");
    fs::create_dir_all(&other).unwrap();
    symlink(&other, record_dir(&f.data)).unwrap();
    assert!(f.save(&ok(vec![row(1, NOW - DAY)]), NOW).warning.is_some());
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);

    fs::remove_file(record_dir(&f.data)).unwrap();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&f.file()), 0o600);
    assert_eq!(mode(&record_dir(&f.data)), 0o700);
}

fn run_record(project: &str, id: &str) -> RunRecord {
    RunRecord {
        brief: None,
        goals: vec![],
        id: id.into(),
        project: project.into(),
        project_name: "My App".into(),
        created: "2026-03-09T10:00:00Z".into(),
        items: vec![ApprovedItem {
            id: "i0".into(),
            text: "Q54 Secret plan".into(),
            hash: "abc123".into(),
            file: "ROADMAP.md".into(),
            line: 3,
            section: String::new(),
            done_when: None,
            shown: None,
        }],
        on_hold: vec![HeldItem {
            id: "i1".into(),
            text: "Another secret".into(),
            reason: "x".into(),
        }],
        limits: Limits {
            per_item_minutes: Some(30),
            per_item_usd: Some(7.25),
            run_usd: Some(99.0),
            run_tokens: Some(5000),
            ..Limits::default()
        },
        lead_prompt: None,
        handoff_file: "h.md".into(),
        oratio_run: None,
        planned: None,
        actual: None,
        notes: None,
        price_table: None,
    }
}

#[test]
fn approvals_hold_no_money_or_text_earlier_runs_are_imported_once_and_clearing_costs_leaves_them() {
    let f = fix();
    let runs = f.data.join("runs");
    fs::create_dir_all(&runs).unwrap();
    let here = plain(&fs::canonicalize(&f.project.path).unwrap());
    for (id, dir) in [("old-1", here.as_str()), ("other-1", "/nowhere/else")] {
        let json = serde_json::to_string(&run_record(dir, id)).unwrap();
        fs::write(runs.join(format!("{id}.json")), json).unwrap();
    }
    let first = page(&f.data, &f.project, 0, NOW);
    assert_eq!(first.status.approvals, 1);
    let before = f.text();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW + 1);
    assert_eq!(page(&f.data, &f.project, 0, NOW + 2).status.approvals, 1);
    assert!(f.text().starts_with(&before));

    let mut new = run_record(&here, "new-2");
    new.created = "2026-03-09T11:00:00Z".into();
    record_approval(&f.data, &f.project, &new, NOW + 3).unwrap();
    // the window knows only the folder when a run is approved
    let dir = Path::new(&f.project.path);
    record_approval_in(&f.data, dir, &new, NOW + 4).unwrap();
    let approvals = entries(&f.log()).1;
    assert_eq!(
        approvals
            .iter()
            .map(|a| (a.run_id.as_str(), a.imported))
            .collect::<Vec<_>>(),
        [("old-1", true), ("new-2", false)]
    );
    assert_eq!(
        approvals[1].items,
        [ApprovedRef {
            id: "Q54".into(),
            hash: "abc123".into()
        }]
    );
    assert_eq!(
        (approvals[1].held, approvals[1].limits.run_tokens),
        (1, Some(5000))
    );
    let text = f.text();
    for no in ["7.25", "99.0", "usd", "Secret plan", "Another secret"] {
        assert!(!text.contains(no), "{no}: {text}");
    }

    let (_, exported) = f.export(Format::Csv, &everything(), false, NOW + 5);
    crate::runcost::clear_run_costs(&runs).unwrap();
    crate::export::clear(&f.data);
    crate::exposure::clear(&f.data);
    crate::prices::clear(&f.data);
    assert_eq!(f.text(), text);
    assert!(Path::new(&exported.path).exists());
}

#[test]
fn linked_worktrees_share_one_record() {
    let f = fix();
    let main = PathBuf::from(&f.project.path);
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&main)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "{args:?}");
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "a"]);
    git(&["worktree", "add", "-q", "../side", "-b", "side"]);
    let side = project(&main.parent().unwrap().join("side"));
    assert_eq!(record_file(&f.data, &side), f.file());
    let name = f.file().file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("my-app-") && name.ends_with(".jsonl"),
        "{name}"
    );
}

#[test]
fn coverage_is_written_only_when_it_adds_and_a_read_of_older_pages_joins_on() {
    let f = fix();
    let newest = landed(
        vec![row(10, NOW - DAY), row(9, NOW - 2 * DAY)],
        "ok",
        Some(oid(8)),
    );
    f.save(&newest, NOW);
    f.save(&newest, NOW + 3600);
    assert_eq!(f.kinds().iter().filter(|k| *k == "read").count(), 1);
    // the next day the same page shows nothing landed since
    f.save(&newest, NOW + DAY);
    assert_eq!(f.kinds().iter().filter(|k| *k == "read").count(), 2);
    let older = landed(
        vec![row(8, NOW - 20 * DAY), row(7, NOW - 30 * DAY)],
        "ok",
        None,
    );
    record_page(&f.data, &f.project, &older, Some(&oid(8)), NOW + DAY);
    assert_eq!(
        coverage(&f.log(), false, i64::MAX),
        [Span {
            from: i64::MIN,
            to: NOW + DAY
        }]
    );
}

#[test]
fn an_export_lists_periods_never_read_history_older_than_the_record_and_facts_not_checked() {
    let f = fix();
    // 1 and 2 March read on the 3rd; 8 and 9 March read on the 10th
    let early = landed(
        vec![row(2, NOW - 8 * DAY), row(1, NOW - 9 * DAY)],
        "ok",
        Some(oid(50)),
    );
    f.save(&early, NOW - 7 * DAY);
    let mut unread = local_row(4, NOW - DAY);
    unread.title = "later".into();
    let late = landed(vec![unread, row(3, NOW - 2 * DAY)], "ok", Some(oid(51)));
    f.save(&late, NOW);

    let (md, e) = f.export(
        Format::Markdown,
        &days("2026-02-01", "2026-03-31"),
        true,
        NOW + 3600,
    );
    assert_eq!(e.gaps, 3, "{md}");
    for want in [
        "History older than the record: nothing before 2026-03-01T00:00:00Z was read.",
        "Never read: 2026-03-03T00:00:00Z to 2026-03-08T00:00:00Z.",
        "Not covered: 2026-03-10T00:00:00Z to 2026-03-10T01:00:00Z, after the last recorded read.",
        "how it landed, checks, reviews, changed files, linked items not checked, 1 commits",
        "changed files not checked, 3 commits",
        WHAT_IT_IS,
        "App version: 9.9.9",
        "time zone UTC",
    ] {
        assert!(md.contains(want), "{want}: {md}");
    }
    // only what landed in the range is listed, and a range inside one read has no gap
    let (csv, e) = f.export(
        Format::Csv,
        &days("2026-03-08", "2026-03-09"),
        true,
        NOW + 3600,
    );
    assert_eq!((e.changes, e.gaps), (2, 0), "{csv}");
    assert!(!csv.contains(&oid(1)) && csv.contains(&oid(3)));
    let (md, e) = f.export(
        Format::Markdown,
        &days("2026-03-09", "2026-03-09"),
        true,
        NOW + 3600,
    );
    assert_eq!(e.changes, 1);
    assert!(md.contains("This does not show that the record is complete."));

    let empty = fix();
    let (md, _) = empty.export(Format::Markdown, &everything(), true, NOW);
    assert!(
        md.contains("No read of this project's history is in the record"),
        "{md}"
    );
}

#[test]
fn titles_are_withheld_from_both_formats_unless_the_text_is_open() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    r.title = "=HYPERLINK(\"x\") <img> [secret](y) | pipe".into();
    f.save(&ok(vec![r.clone()]), NOW);
    r.title = "Renamed secret".into();
    f.save(&ok(vec![r]), NOW + 1);
    for format in [Format::Markdown, Format::Csv] {
        let (shut, e) = f.export(format, &everything(), false, NOW + 2);
        assert!(e.redacted);
        assert!(
            !shut.contains("secret") && !shut.contains("HYPERLINK"),
            "{shut}"
        );
        assert!(shut.contains(crate::share::WITHHELD) && shut.contains("pull request #1"));
        let (open, e) = f.export(format, &everything(), true, NOW + 2);
        assert!(!e.redacted && open.contains("Renamed secret") && open.contains("HYPERLINK"));
        match format {
            Format::Markdown => assert!(open.contains("&lt;img> \\[secret](y) \\| pipe"), "{open}"),
            Format::Csv => assert!(
                open.contains("\"title: '=HYPERLINK") || open.contains("title: =HYPERLINK"),
                "{open}"
            ),
        }
    }
    // the same second never overwrites
    let (_, a) = f.export(Format::Csv, &everything(), true, NOW + 9);
    let (_, b) = f.export(Format::Csv, &everything(), true, NOW + 9);
    assert_ne!(a.path, b.path);
    assert!(a.path.contains("audit-exports"));
}

#[test]
fn a_csv_cell_from_a_title_cannot_start_a_formula() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    r.title = "=1+1".into();
    f.save(&ok(vec![r]), NOW);
    let (csv, _) = f.export(Format::Csv, &everything(), true, NOW);
    assert!(csv.contains(",'=1+1,"), "{csv}");
}

#[test]
fn a_range_that_does_not_hold_together_is_refused() {
    let f = fix();
    let bad = [
        Range::default(),
        Range {
            time_zone: "a\nb".into(),
            ..Range::default()
        },
        Range {
            from_day: Some("2026-03-01".into()),
            ..everything()
        },
        Range {
            from_secs: Some(0),
            ..days("2026-03-01", "2026-03-02")
        },
        Range {
            from_day: Some("2026-13-01".into()),
            ..days("2026-03-01", "2026-03-02")
        },
        days("2026-03-05", "2026-03-01"),
    ];
    for range in bad {
        let got = audit::export(&f.data, &f.project, Format::Csv, &range, true, "1", NOW);
        assert!(got.is_err(), "{range:?}");
    }
}

#[test]
fn the_saved_record_is_paged_newest_first() {
    let f = fix();
    let rows: Vec<Row> = (0..PAGE as u32 + 5)
        .rev()
        .map(|n| row(n, NOW - DAY + i64::from(n)))
        .collect();
    f.save(&ok(rows), NOW);
    let first = page(&f.data, &f.project, 0, NOW);
    assert_eq!(
        (first.total, first.entries.len(), first.next),
        (55, PAGE, Some(50))
    );
    let Entry::Change(c) = &first.entries[0] else {
        panic!()
    };
    assert_eq!(c.facts.sha, oid(54));
    let second = page(&f.data, &f.project, 50, NOW);
    assert_eq!((second.entries.len(), second.next), (5, None));
    let v = serde_json::to_value(&second).unwrap();
    assert_eq!(v["entries"][0]["kind"], "change");
    assert_eq!(v["entries"][0]["reviewPeople"], "none");
}

#[cfg(unix)]
#[test]
fn an_export_says_approvals_may_be_missing_without_naming_a_folder() {
    use std::os::unix::fs::PermissionsExt;
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let runs = f.data.join("runs");
    fs::create_dir_all(&runs).unwrap();
    let here = plain(&fs::canonicalize(&f.project.path).unwrap());
    let json = serde_json::to_string(&run_record(&here, "old-1")).unwrap();
    fs::write(runs.join("old-1.json"), json).unwrap();
    fs::set_permissions(f.file(), fs::Permissions::from_mode(0o400)).unwrap();
    // root writes to a read-only file all the same, as in Claude Code's cloud: nothing to test there
    if fs::OpenOptions::new().append(true).open(f.file()).is_ok() {
        return;
    }
    for format in [Format::Markdown, Format::Csv] {
        let (text, _) = f.export(format, &everything(), true, NOW + 1);
        assert!(text.contains("Some run approvals may be missing"), "{text}");
        assert!(!text.contains(&f.data.to_string_lossy().into_owned()));
    }
    fs::set_permissions(f.file(), fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn no_data_folder_is_a_warning_and_nothing_saved() {
    let s = unavailable("no data folder");
    assert_eq!(
        s.warning.as_deref(),
        Some("Not saved to the record: no data folder")
    );
    assert_eq!((s.changes, s.approvals, s.file.as_str()), (0, 0, ""));
}

fn git_in(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "{args:?}");
}

#[test]
fn an_old_commit_date_does_not_stretch_what_was_read() {
    let f = fix();
    // committed two months before it was pushed straight to the branch, at the bottom of the page
    let mut old = row(1, NOW - 60 * DAY);
    old.how = How {
        kind: "direct",
        number: None,
        base: None,
    };
    let rows = vec![
        row(4, NOW - DAY),
        row(3, NOW - 2 * DAY),
        row(2, NOW - 3 * DAY),
        old,
    ];
    f.save(&landed(rows, "ok", Some(oid(9))), NOW);
    assert_eq!(coverage(&f.log(), false, NOW)[0].from, NOW - 3 * DAY);
    // without any pull request, the middle date
    let f = fix();
    let mut rows = vec![
        row(3, NOW - DAY),
        row(2, NOW - 2 * DAY),
        row(1, NOW - 60 * DAY),
    ];
    rows.iter_mut().for_each(|r| r.how.kind = "direct");
    f.save(&landed(rows, "ok", Some(oid(9))), NOW);
    assert_eq!(coverage(&f.log(), false, NOW)[0].from, NOW - 2 * DAY);
}

#[test]
fn a_clock_that_was_ahead_does_not_hide_unread_periods() {
    let f = fix();
    let page = |n: u32, t: i64| landed(vec![row(n, t)], "ok", Some(oid(99)));
    f.save(&page(1, NOW - DAY), NOW + 30 * DAY);
    assert_eq!(coverage(&f.log(), false, NOW)[0].to, NOW - DAY);
    // the clock is put right; much later a page no longer reaches back
    f.save(&page(2, NOW + 2 * DAY), NOW + 2 * DAY);
    f.save(&page(3, NOW + 40 * DAY), NOW + 40 * DAY);
    let spans = coverage(&f.log(), false, NOW + 40 * DAY);
    assert_eq!(spans.len(), 3, "{spans:?}");
}

#[test]
fn a_clock_that_was_ahead_is_held_to_githubs_time_with_nothing_written_later() {
    let f = fix();
    let mut page = landed(vec![row(1, NOW - DAY)], "ok", Some(oid(99)));
    page.answered_by = Some(NOW + 3600);
    f.save(&page, NOW + 30 * DAY);
    // real time has passed the wrong stamp, and nothing contradicts it
    assert_eq!(coverage(&f.log(), false, NOW + 40 * DAY)[0].to, NOW + 3600);
}

#[test]
fn a_finished_failure_is_not_undone_by_a_run_in_progress() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    r.checks = "failed";
    r.after_known = false;
    let mut after = row(2, NOW - DAY);
    after.failed_after_merge = true;
    after.merged_checks = "failed";
    f.save(&ok(vec![r.clone(), after.clone()]), NOW);
    let before = f.text();
    for state in ["pending", "none"] {
        r.checks = state;
        after.failed_after_merge = false;
        after.merged_checks = state;
        f.save(&ok(vec![r.clone(), after.clone()]), NOW + 1);
    }
    assert_eq!(f.text(), before);
    r.checks = "passed";
    after.merged_checks = "passed";
    f.save(&ok(vec![r, after]), NOW + 2);
    let c = f.changes();
    assert!(c
        .iter()
        .any(|c| c.facts.checks == "passed" && c.facts.sha == oid(1)));
    assert!(c.iter().all(|c| c.facts.failed_after_merge != Some(true)));
}

#[test]
fn commits_of_an_untold_default_branch_are_not_saved() {
    let f = fix();
    let mut page = landed(vec![local_row(1, NOW - DAY)], "off", None);
    page.notes = vec![NO_DEFAULT];
    let s = f.save(&page, NOW);
    assert!(s.warning.unwrap().contains("not saved"));
    assert!(f.log().events.is_empty());
}

#[test]
fn a_grouped_commit_is_not_exported_as_a_change_of_its_own() {
    let f = fix();
    let alone = landed(
        vec![local_row(2, NOW - DAY), local_row(1, NOW - DAY)],
        "off",
        None,
    );
    f.save(&alone, NOW);
    let mut group = row(2, NOW - DAY);
    group.shas = vec![oid(2), oid(1)];
    f.save(&ok(vec![group]), NOW + 1);
    let (md, e) = f.export(Format::Markdown, &everything(), true, NOW + 2);
    assert_eq!(e.changes, 1);
    assert!(md.contains("## Landed changes (1)"), "{md}");
    assert!(md.contains("part of: not known ->"), "{md}");
}

#[test]
fn a_folder_within_a_repository_has_its_own_record_and_keeps_titles_closed() {
    let f = fix();
    let outer = PathBuf::from(&f.project.path);
    git_in(&outer, &["init", "-q"]);
    let (a, b) = (outer.join("a"), outer.join("b"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    let (a, b) = (project(&a), project(&b));
    assert_ne!(record_file(&f.data, &a), record_file(&f.data, &b));
    assert_ne!(record_file(&f.data, &a), f.file());
    record_page(&f.data, &a, &ok(vec![row(1, NOW - DAY)]), None, NOW);
    let e = audit::export(&f.data, &a, Format::Csv, &everything(), true, "9", NOW).unwrap();
    let text = fs::read_to_string(&e.path).unwrap();
    assert!(e.redacted && !text.contains("Secret title"), "{text}");
}

#[test]
fn another_repository_at_the_same_folder_does_not_get_the_old_titles() {
    let f = fix();
    let dir = PathBuf::from(&f.project.path);
    git_in(&dir, &["init", "-q"]);
    let url = "https://github.com/example/old.git";
    git_in(&dir, &["remote", "add", "origin", url]);
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let (text, e) = f.export(Format::Csv, &everything(), true, NOW + 1);
    assert!(!e.redacted && text.contains("Secret title 1"), "{text}");
    let url = "https://github.com/example/new.git";
    git_in(&dir, &["remote", "set-url", "origin", url]);
    let (text, e) = f.export(Format::Csv, &everything(), true, NOW + 2);
    assert!(e.redacted && !text.contains("Secret title"), "{text}");
}

#[cfg(unix)]
#[test]
fn an_export_is_for_the_owner_alone_and_follows_no_link() {
    use std::os::unix::fs::PermissionsExt;
    let f = fix();
    f.save(&ok(vec![row(1, NOW - DAY)]), NOW);
    let (_, e) = f.export(Format::Csv, &everything(), true, NOW);
    let mode = fs::metadata(&e.path).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
    let dir = audit::audit_dir(&f.data);
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(f.data.parent().unwrap(), &dir).unwrap();
    let all = everything();
    let r = audit::export(&f.data, &f.project, Format::Csv, &all, true, "9", NOW);
    assert!(r.unwrap_err().contains("symlink"));
}

#[test]
fn a_model_named_later_is_added_and_never_taken_away() {
    let f = fix();
    let offline = |models: &[&str]| {
        let mut r = local_row(1, NOW - DAY);
        r.models = models.iter().map(|m| m.to_string()).collect();
        landed(vec![r], "off", None)
    };
    // as saved before the names were kept, then read again, by git alone each time
    f.save(&offline(&[]), NOW);
    f.save(&offline(&["Claude Opus 5.6"]), NOW + 60);
    f.save(&offline(&[]), NOW + 120);
    let c = f.changes().remove(0);
    assert_eq!(c.facts.models, ["Claude Opus 5.6"]);
    assert_eq!(c.corrections.len(), 1);
    assert_eq!(c.facts.how.kind, "unknown");
}

#[test]
fn a_session_line_found_later_is_a_correction_and_one_removed_later_stays() {
    let f = fix();
    let mut r = row(1, NOW - DAY);
    f.save(&ok(vec![r.clone()]), NOW);
    r.runs = vec!["0123456789abcdef".into()];
    f.save(&ok(vec![r.clone()]), NOW + 10);
    r.runs = vec![];
    let lines = f.text().lines().count();
    f.save(&ok(vec![r]), NOW + 20);
    assert_eq!(f.text().lines().count(), lines);
    let c = &entries(&f.log()).0[0];
    assert_eq!(c.facts.runs, ["0123456789abcdef"]);
    assert_eq!(c.corrections.len(), 1);
}

#[test]
fn a_change_saved_as_cursors_that_is_grok_builds_is_put_right_when_read_again() {
    let sign = |s: &str| {
        let w: Vec<&str> = s.split(' ').collect();
        Sign {
            agent: w[0].into(),
            role: w[1].into(),
            confidence: w[2].into(),
        }
    };
    let of = |kind: &str, signs: &[&str]| Facts {
        how: HowFact {
            kind: kind.into(),
            ..HowFact::default()
        },
        agents: signs.iter().map(|s| sign(s)).collect(),
        ..Facts::default()
    };
    let check = |old: (&str, &[&str]), new: (&str, &[&str]), want: &[&str]| {
        let got = corrected(&of(old.0, old.1), &of(new.0, new.1), false, true);
        let want: Vec<Sign> = want.iter().map(|s| sign(s)).collect();
        assert_eq!(got.agents, want, "{old:?} {new:?}");
    };
    let (cursor, helped) = ("cursor authored high", "cursor involved high");
    let (branch, grok) = ("cursor authored medium", "grok authored low");
    for kind in ["pull", "unknown"] {
        check((kind, &[cursor, helped]), (kind, &[grok]), &[helped, grok]);
    }
    // weaker signs of Cursor's own do not keep the wrong one
    for kind in ["pull", "unknown"] {
        let (old, new) = ((kind, &[cursor][..]), (kind, &[branch, grok][..]));
        check(old, new, &[branch, grok]);
    }
    check(("unknown", &[cursor]), ("pull", &[grok]), &[grok]);
    let fewer = Facts {
        commits: 2,
        ..of("pull", &[cursor])
    };
    for (old, whole) in [(fewer, true), (of("pull", &[cursor]), false)] {
        let kept = corrected(&old, &of("pull", &[grok]), false, whole).agents;
        assert_eq!(kept, [sign(cursor), sign(grok)]);
    }
    // git alone does not take back what GitHub said
    check(("pull", &[cursor]), ("unknown", &[grok]), &[cursor]);
    check(("pull", &[cursor]), ("direct", &[grok]), &[cursor, grok]);
    // nor a read that saw less, and the next whole one still does
    check(("pull", &[cursor, grok]), ("pull", &[grok]), &[grok]);
    // both signed it, or it was told by something else
    check(
        ("pull", &[cursor]),
        ("pull", &[cursor, grok]),
        &[cursor, grok],
    );
    check(("pull", &[branch]), ("pull", &[grok]), &[branch, grok]);
    check(("pull", &[cursor]), ("pull", &[]), &[cursor]);
}
