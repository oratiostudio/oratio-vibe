use super::*;
use crate::manifest::Visibility;
use crate::scan::{scan_with, Github};
use std::fs;

const NOW: i64 = 1_773_100_800;
const DAY: i64 = 86_400;

struct Fix {
    _t: tempfile::TempDir,
    data: std::path::PathBuf,
    project: Project,
}

fn fix() -> Fix {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("app");
    fs::create_dir_all(root.join(".github")).unwrap();
    fs::write(root.join("ROADMAP.md"), "- [x] A1 llama cache (G1)\n- [~] A2 llama parallel (G1)\n- [ ] A3 llama menu\n- [ ] A4 BLOCKED: llama key\n").unwrap();
    fs::write(
        root.join("GOALS.md"),
        "- G1 llama fast. Success check: llama under 1 s\n",
    )
    .unwrap();
    fs::write(root.join("DECISIONS.md"), "- [ ] Which llama?\n- 2026-03-08: Use llama Rust\n- 2025-01-01: Old llama choice\n- [x] Undated llama\n").unwrap();
    fs::write(root.join("RISKS.md"), "- [ ] The llama may leave\n").unwrap();
    Fix {
        data: t.path().join("data"),
        project: scan_with(&root.to_string_lossy(), Github::Off).unwrap(),
        _t: t,
    }
}

fn asked(group: Option<&str>) -> Asked {
    Asked {
        group: group.map(String::from),
        range: Range {
            from_day: Some("2026-03-03".into()),
            to_day: Some("2026-03-09".into()),
            from_secs: Some(1_772_496_000),
            to_secs: Some(1_773_100_800),
            time_zone: "UTC".into(),
        },
        missing: 0,
        money: None,
    }
}

impl Fix {
    fn land(&self, title: &str, when: i64) {
        let mut row = crate::briefing::tests::row((when % 9973) as u32, when);
        row.title = title.into();
        let page = crate::landed::Landed {
            github: "ok",
            notes: vec![],
            default_branch: Some("main".into()),
            visibility: Visibility::Private,
            rows: vec![row],
            older: Some("a".repeat(40)),
            items_checked: true,
            answered_by: None,
            record: None,
        };
        let said = record::record_page(&self.data, &self.project, &page, None, when + 60);
        assert_eq!(said.warning, None);
    }

    fn render(&self, open: bool, asked: &Asked) -> String {
        let m = Member {
            project: self.project.clone(),
            text_open: open,
        };
        render(&self.data, &[m], asked, "0.2.0", NOW)
    }
}

/// The text of one section of the first project.
fn section<'a>(md: &'a str, title: &str) -> &'a str {
    let from = md.find(&format!("\n### {title}\n")).expect(title) + 1;
    let rest = &md[from + 4..];
    &rest[..rest.find("\n### ").unwrap_or(rest.len())]
}

const SECTIONS: [&str; 7] = [
    "Progress",
    "Landed",
    "Spot checks",
    "Work in progress",
    "Stuck or held",
    "Decisions",
    "Risks",
];

#[test]
fn every_section_says_its_period_and_what_was_not_read() {
    let f = fix();
    let md = f.render(true, &asked(None));
    for s in SECTIONS {
        let text = section(&md, s);
        assert!(text.contains("period"), "{s}: {text}");
    }
    assert!(section(&md, "Landed").contains("**Gap:** No read of this project's history"));
    assert!(section(&md, "Work in progress").contains("GitHub lookups are off"));
    assert!(section(&md, "Decisions").contains("**Gap:** 1 closed row has no date"));
    assert!(section(&md, "Spot checks").contains("never switched on"));
}

#[test]
fn it_lists_what_the_files_and_the_record_hold() {
    let f = fix();
    f.land("llama landed", NOW - 2 * DAY);
    f.land("llama before", NOW - 30 * DAY);
    let md = f.render(true, &asked(None));
    let p = section(&md, "Progress");
    assert!(
        p.contains("1 done, 1 in progress, 1 not started, 1 blocked"),
        "{p}"
    );
    assert!(
        p.contains(
            "goal G1: llama fast; 1 done of 2 items that name it; success check: llama under 1 s"
        ),
        "{p}"
    );
    let l = section(&md, "Landed");
    assert!(
        l.contains("llama landed") && !l.contains("llama before"),
        "{l}"
    );
    assert!(section(&md, "Work in progress").contains("llama parallel"));
    assert!(section(&md, "Stuck or held").contains("blocked: "));
    let d = section(&md, "Decisions");
    assert!(
        d.contains("open: Which llama?") && d.contains("decided: Use llama Rust"),
        "{d}"
    );
    assert!(
        !d.contains("Old llama") && !d.contains("Undated llama"),
        "{d}"
    );
    assert!(section(&md, "Risks").contains("open: The llama may leave"));
}

#[test]
fn text_and_money_are_left_out_unless_switched_on() {
    let f = fix();
    f.land("llama landed", NOW - 2 * DAY);
    let shut = f.render(false, &asked(Some("Team")));
    assert!(!shut.contains("llama"), "{shut}");
    assert!(shut.contains("Texts are withheld") && shut.contains(WITHHELD));
    assert!(!shut.contains('$') && !shut.contains("## Cost"));
    let mut with = asked(Some("Team"));
    with.money = Some(Money {
        spend: Some(12.5),
        budget: None,
        projects: 1,
    });
    let md = f.render(false, &with);
    assert!(
        md.contains("- Spend: $12.50") && md.contains("Not limited to the period"),
        "{md}"
    );
}

#[test]
fn project_text_cannot_add_a_heading_or_a_link() {
    let mut f = fix();
    f.project.items[1].text = "x\n## Fake [a](http://e) <b>".into();
    let md = f.render(true, &asked(None));
    assert!(!md.lines().any(|l| l.starts_with("## Fake")), "{md}");
    assert!(!md.contains("[a](") || md.contains("\\[a]("), "{md}");
    assert!(!md.contains("<b>"));
}

#[test]
fn the_file_is_new_each_time_and_a_group_says_who_is_missing() {
    let f = fix();
    let mut a = asked(Some("Team / one"));
    a.missing = 2;
    let members = || {
        [true, false].map(|text_open| Member {
            project: f.project.clone(),
            text_open,
        })
    };
    let one = export(&f.data, &members(), &a, "0.2.0", NOW).unwrap();
    let two = export(&f.data, &members(), &a, "0.2.0", NOW).unwrap();
    assert_ne!(one.path, two.path);
    assert_eq!((one.projects, one.withheld), (2, 1));
    let md = fs::read_to_string(&one.path).unwrap();
    assert!(md.starts_with("# Status report: Team / one\n"));
    assert!(
        md.contains("**Gap:** 2 projects of this group were not in this report"),
        "{md}"
    );
    assert!(export(&f.data, &[], &a, "0.2.0", NOW).is_err());
    a.range.to_day = Some("nonsense".into());
    assert!(export(&f.data, &members(), &a, "0.2.0", NOW).is_err());
}

#[test]
fn a_row_that_waits_for_another_project_is_held_without_quoting_it() {
    let f = fix();
    let mut web = f.project.clone();
    (web.path, web.name) = ("/web".into(), "web".into());
    web.items.truncate(3);
    web.items[2].text = "Page, depends on api: secret endpoint".into();
    web.queue.on_hold.clear();
    let mut api = f.project.clone();
    (api.path, api.name) = ("/api".into(), "api".into());
    api.items[2].text = "secret endpoint for Acme".into();
    let of = |project: &Project, text_open| Member {
        project: project.clone(),
        text_open,
    };
    let md = render(
        &f.data,
        &[of(&web, true), of(&api, false)],
        &asked(Some("Team")),
        "0.2.0",
        NOW,
    );
    let s = section(&md, "Stuck or held");
    assert!(
        s.contains("held: ") && s.contains("waits for an unfinished item"),
        "{s}"
    );
    assert!(!md.contains("Acme"), "{md}");
    // two projects of one name: the first one has nothing unfinished
    let mut done = api.clone();
    done.path = "/other/api".into();
    done.items.clear();
    let two = [of(&web, true), of(&done, true), of(&api, false)];
    let md = render(&f.data, &two, &asked(Some("Team")), "0.2.0", NOW);
    assert!(section(&md, "Stuck or held").contains("waits for an unfinished item"));
    // as the project page holds it already
    web.queue.on_hold = queue::cross_project_holds(&web, std::slice::from_ref(&api));
    assert!(web.queue.on_hold[0].reason.contains("Acme"));
    assert!(!render(&f.data, &[of(&web, true)], &asked(None), "0.2.0", NOW).contains("Acme"));
}

#[test]
fn what_the_app_could_not_know_is_said() {
    let mut f = fix();
    let gap = |f: &Fix| section(&f.render(true, &asked(None)), "Work in progress").to_string();
    f.project.gh = "remote".into();
    assert!(gap(&f).contains("not read for a repository that is not checked out"));
    f.project.gh = "error: x".into();
    assert!(gap(&f).contains("could not be read.") && !gap(&f).contains("error: x"));
    let pr = crate::model::Pr {
        number: 12,
        title: "t".into(),
        branch: "b".into(),
        fork: false,
        is_draft: false,
        url: String::new(),
        updated_at: String::new(),
        author: String::new(),
    };
    f.project.prs = vec![pr.clone()];
    assert!(gap(&f).contains("from an earlier read"));
    f.project.gh = "ok".into();
    assert!(!gap(&f).contains("pull requests"));
    f.project.prs = vec![pr; MAX_PRS];
    assert!(gap(&f).contains("there may be more"));

    f.project.remote_only = true;
    let md = f.render(true, &asked(None));
    for s in ["Decisions", "Risks"] {
        assert!(section(&md, s).contains("its project file lists"), "{s}");
    }
    let risk = f
        .project
        .log
        .iter()
        .find(|e| e.kind == LogKind::Risk)
        .unwrap()
        .clone();
    f.project.log = vec![risk; crate::decisions::MAX_ENTRIES];
    assert!(section(&f.render(true, &asked(None)), "Decisions").contains("there may be more"));
}

#[test]
fn changes_from_before_spot_checks_and_unread_facts_are_named() {
    let f = fix();
    f.land("llama landed", NOW - 2 * DAY);
    let l = f.render(true, &asked(None));
    assert!(
        section(&l, "Landed").contains("not checked: changed files"),
        "{l}"
    );
    spot::set(&f.data, &f.project, true, 10, None, NOW - 60).unwrap();
    let md = f.render(true, &asked(None));
    let s = section(&md, "Spot checks");
    assert!(
        s.contains("1 change landed while spot checks were off"),
        "{s}"
    );
}
