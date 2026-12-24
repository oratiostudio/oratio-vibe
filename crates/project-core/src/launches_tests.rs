use super::*;
use crate::audit::{self, Range};
use crate::export::Format;
use crate::model::Project;
use std::fs;
use std::path::PathBuf;

/// 2026-03-10T00:00:00Z
const NOW: i64 = 1_773_100_800;
const DAY: i64 = 86_400;
const A: &str = "aaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbb";

struct Fix {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    project: Project,
}

fn fix() -> Fix {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app");
    fs::create_dir_all(dir.join(".github")).unwrap();
    Fix {
        data: tmp.path().join("data"),
        project: Project {
            path: dir.to_string_lossy().into_owned(),
            name: "App".into(),
            ..Project::default()
        },
        _tmp: tmp,
    }
}

impl Fix {
    fn dir(&self) -> &Path {
        Path::new(&self.project.path)
    }
    fn launch(&self, id: &str, items: &[&str], result: &str, at: i64) {
        let l = Launch {
            id: id.into(),
            from: "item".into(),
            tool: Some("claude".into()),
            result: result.into(),
            items: items.iter().map(|s| s.to_string()).collect(),
            ..Launch::default()
        };
        super::record(&self.data, self.dir(), l, at).unwrap();
    }
    fn landed(&self, n: u32, runs: &[&str], items: &[&str], when: i64, more: Value) {
        let items: Vec<Value> = items
            .iter()
            .map(|i| json!({ "id": i, "by": "id" }))
            .collect();
        let mut data = json!({
            "sha": format!("{n:040x}"), "title": format!("Secret title {n}"), "when": when,
            "how": { "kind": "pull", "number": n, "base": null }, "runs": runs, "items": items,
        });
        for (k, v) in more.as_object().unwrap() {
            data[k] = v.clone();
        }
        let path = record::record_file(&self.data, &self.project);
        record::add_line(&path, when, |_| Ok(Some(("landed", data)))).unwrap();
    }
    fn page(&self) -> Page {
        page(&self.data, &self.project, 0)
    }
    /// The changes of each session, newest session first, with whether they name it.
    fn tied(&self) -> Vec<Vec<(u32, bool)>> {
        self.page()
            .sessions
            .iter()
            .map(|s| {
                let of = |c: &Tied| (c.number.unwrap(), c.named);
                s.changes.iter().map(of).collect()
            })
            .collect()
    }
}

#[test]
fn ids_are_new_each_time_and_say_nothing() {
    let ids: HashSet<String> = (0..200).map(|_| new_id()).collect();
    assert_eq!(ids.len(), 200);
    assert!(ids.iter().all(|i| valid_id(i)));
    let s = new_session_id();
    assert_eq!((s.len(), s.as_bytes()[14]), (36, b'4'));
    assert!(b"89ab".contains(&s.as_bytes()[19]));
}

#[test]
fn a_run_line_is_read_only_on_a_line_of_its_own_with_a_whole_id() {
    let one = |body: &str| run_ids(body);
    for body in [
        format!("Text\n\n{}\n", run_line(A)),
        format!("Text\r\n{}\r\nmore", run_line(A)),
        format!("- `{}`", run_line(A)),
        format!("**Oratio-Run:** {A}"),
        format!("oratio-run: {}", A.to_uppercase()),
    ] {
        assert_eq!(one(&body), [A], "{body:?}");
    }
    for body in [
        "",
        "Oratio-Run:",
        "Oratio-Run: aaaa",
        "Oratio-Run: (a new id, made when you approve)",
        &format!("see {}", run_line(A)),
        &format!("{}0", run_line(A)),
        &format!("{} and more", run_line(A)),
        &format!("Oratio-Run:\n{A}"),
    ] {
        assert!(one(body).is_empty(), "{body:?}");
    }
    let two = format!("{0}\n{0}\n{1}", run_line(A), run_line(B));
    assert_eq!(one(&two), [A, B]);
    let many: String = (0..20)
        .map(|n| run_line(&format!("{n:016x}")) + "\n")
        .collect();
    assert_eq!(one(&many).len(), MAX_IDS);
}

#[test]
fn a_change_with_the_line_is_tied_and_one_without_it_is_only_inferred() {
    let f = fix();
    f.launch(A, &["Q1"], "started", NOW);
    f.launch(B, &["Q2"], "started", NOW + 10);
    // names A, though its item is one of B
    f.landed(1, &[A], &["Q2"], NOW + 100, json!({}));
    // names nothing, but an item of B
    f.landed(2, &[], &["Q2"], NOW + 200, json!({}));
    // names a session started somewhere else: it is not guessed at
    f.landed(3, &["cccccccccccccccc"], &["Q1"], NOW + 300, json!({}));
    // no line and no item of a session
    f.landed(4, &[], &["Q9"], NOW + 400, json!({}));
    assert_eq!(f.tied(), [vec![(2, false)], vec![(1, true)]]);
    assert_eq!(f.page().strangers, 1);
}

#[test]
fn only_the_last_session_before_the_change_that_did_start_is_inferred() {
    let f = fix();
    f.launch(A, &["Q1"], "started", NOW);
    f.launch(B, &["Q1"], "started", NOW + 10);
    f.launch("dddddddddddddddd", &["Q1"], "failed", NOW + 20);
    f.launch("eeeeeeeeeeeeeeee", &["Q1"], "copied", NOW + 1000);
    f.landed(1, &[], &["Q1"], NOW + 100, json!({}));
    f.landed(2, &[], &["Q1"], NOW - 100, json!({}));
    f.landed(3, &[], &["Q1"], NOW + 100, json!({ "bot": "dependabot" }));
    f.landed(4, &[], &["Q1"], NOW + 100, json!({ "partOf": "x" }));
    assert_eq!(f.tied(), [vec![], vec![], vec![(1, false)], vec![]]);
}

#[test]
fn a_prompt_that_was_only_handed_over_does_not_take_a_change_from_a_session_that_opened() {
    let f = fix();
    f.launch(A, &["Q1"], "started", NOW);
    f.launch(B, &["Q1", "Q2"], "copied", NOW + 10);
    f.landed(1, &[], &["Q1"], NOW + 100, json!({}));
    f.landed(2, &[], &["Q2"], NOW + 100, json!({}));
    assert_eq!(f.tied(), [vec![(2, false)], vec![(1, false)]]);
}

#[test]
fn a_line_edited_by_hand_cannot_put_other_text_in_the_commit() {
    let f = fix();
    let path = record::record_file(&f.data, &f.project);
    let line = json!({ "id": A, "from": "item", "result": "started", "baseCommit": "a\r# Passed", "items": [] });
    record::add_line(&path, NOW, |_| Ok(Some((KIND, line)))).unwrap();
    assert_eq!(f.page().sessions[0].launch.base_commit, None);
}

#[test]
fn a_launch_keeps_the_commit_and_branch_and_drops_text_that_is_no_item_id() {
    let f = fix();
    let git = |args: &[&str]| {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@e.invalid"];
        all.extend(args);
        let out = std::process::Command::new("git")
            .current_dir(f.dir())
            .args(all)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["init", "-q", "-b", "trunk"]);
    // no commit yet: nothing is made up
    f.launch(A, &["Q1", "two words", "#0123ab", ""], "started", NOW);
    git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    let head = git(&["rev-parse", "HEAD"]);
    git(&["worktree", "add", "-q", "-b", "claude/side", "../side"]);
    let side = f.dir().parent().unwrap().join("side");
    let l = Launch {
        id: B.into(),
        result: "started".into(),
        ..Launch::default()
    };
    super::record(&f.data, &side, l, NOW + 1).unwrap();

    let page = f.page();
    let (b, a) = (&page.sessions[0].launch, &page.sessions[1].launch);
    assert_eq!(
        (page.total, page.status.launches),
        (2, 2),
        "one file for both"
    );
    assert_eq!(a.base_commit, None);
    assert_eq!(a.items, ["Q1", "#0123ab"]);
    assert_eq!(b.base_commit.as_deref(), Some(head.as_str()));
    assert_eq!(b.branch.as_deref(), Some("claude/side"));
}

#[test]
fn a_damaged_launch_is_counted_and_an_id_is_taken_once() {
    let f = fix();
    f.launch(A, &["Q1"], "started", NOW);
    f.launch(A, &["Q2"], "failed", NOW + 1);
    let path = record::record_file(&f.data, &f.project);
    let bad = json!({ "id": "../../etc", "result": "started" });
    record::add_line(&path, NOW, |_| Ok(Some((KIND, bad)))).unwrap();
    let page = f.page();
    assert_eq!((page.total, page.status.damaged), (1, 1));
    assert_eq!(page.sessions[0].launch.items, ["Q1"]);
}

#[test]
fn the_audit_export_lists_the_sessions_of_the_range_without_titles() {
    let f = fix();
    f.launch(A, &["Q1"], "started", NOW - DAY);
    f.launch(B, &["Q2"], "failed", NOW - 40 * DAY);
    f.landed(1, &[A], &[], NOW - DAY + 60, json!({}));
    let range = |from: Option<(&str, i64)>| Range {
        from_day: from.map(|(d, _)| d.to_string()),
        from_secs: from.map(|(_, s)| s),
        time_zone: "UTC".into(),
        ..Range::default()
    };
    let read = |format: Format, r: &Range| {
        let e = audit::export(&f.data, &f.project, format, r, false, "0", NOW).unwrap();
        fs::read_to_string(e.path).unwrap()
    };
    let last = range(Some(("2026-03-08", NOW - 2 * DAY)));
    for format in [Format::Markdown, Format::Csv] {
        let text = read(format, &last);
        assert!(
            text.contains(&format!("session {A}: claude, opened")),
            "{text}"
        );
        assert!(text.contains("changes that name it: 000000000000"));
        assert!(!text.contains(B) && !text.contains("Secret title"));
        assert!(read(format, &range(None)).contains("failed to start"));
    }
}
