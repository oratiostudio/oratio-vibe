use super::*;
use std::fs;

const NOW: i64 = 1_798_000_000;

struct Fix {
    data: tempfile::TempDir,
    dir: tempfile::TempDir,
    p: Project,
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    Fix {
        data: tempfile::tempdir().unwrap(),
        p: Project {
            path: dir.path().to_string_lossy().into_owned(),
            ..Default::default()
        },
        dir,
    }
}

/// The parts of a PNG file, without real pixels or checksums, and something to tell it apart.
fn png_of(w: u32, h: u32, more: &str) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |name: &[u8], data: &[u8]| {
        b.extend((data.len() as u32).to_be_bytes());
        b.extend(name);
        b.extend(data);
        b.extend([0; 4]);
    };
    let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    part(b"IHDR", &head);
    part(b"IDAT", more.as_bytes());
    part(b"IEND", b"");
    b
}

impl Fix {
    fn put(&self, rel: &str, b: impl AsRef<[u8]>) {
        let at = self.dir.path().join(rel);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, b).unwrap();
    }
    fn screens(&self, item: &str) -> Screens {
        screens(self.data.path(), &self.p, item).unwrap()
    }
    fn skipped(&self, item: &str) -> Vec<(String, Skip)> {
        let all = self.screens(item).skipped.into_iter();
        all.map(|s| (s.name, s.why)).collect()
    }
    fn approve(&self, item: &str) -> Result<(), String> {
        let digest = self.screens(item).digest.unwrap();
        approve(self.data.path(), &self.p, item, &digest, NOW)
    }
    fn state(&self, item: &str) -> State {
        let all = read(self.data.path(), &self.p).changes;
        let listed = all.into_iter().find(|c| c.item == item).unwrap().state;
        assert_eq!(listed, self.screens(item).state);
        listed
    }
    fn record(&self) -> std::path::PathBuf {
        record::record_file(self.data.path(), &self.p)
    }
}

#[test]
fn a_flow_is_a_heading_with_who_goal_and_steps() {
    let md = "# Flows\n\nIntro.\n\n## **Order** bread\n\nWho: a [baker](x.md)\n**Goal:** bread on time\n\n1. Opens the page\n2) Picks a loaf\n\n## Pay\nWho: TBD\n1.\n```\n1. code\n```\n";
    let (all, more) = parse(md);
    assert!(!more);
    assert_eq!(
        all[0],
        Flow {
            name: "Order bread".into(),
            who: Some("a baker".into()),
            goal: Some("bread on time".into()),
            steps: vec!["Opens the page".into(), "Picks a loaf".into()],
            more: false,
            line: 5,
        }
    );
    assert_eq!(all[1].name, "Pay");
    assert_eq!((&all[1].who, &all[1].goal), (&None, &None));
    assert!(all[1].steps.is_empty());
}

#[test]
fn a_heading_may_be_indented_and_a_title_ends_a_flow() {
    let (all, _) = parse("## A\n1. one\n  ##\tB ##\n1. two\n##\n# Notes\n1. three\n");
    let got: Vec<_> = all.iter().map(|f| (&f.name[..], f.steps.len())).collect();
    assert_eq!(got, [("A", 1), ("B", 1), ("", 0)]);
}

#[test]
fn what_is_not_shown_of_a_flow_is_said() {
    for more in ["Some prose", "- a bullet", "### Part", "Who: another"] {
        let (all, _) = parse(&format!("## A\nWho: x\n{more}\n"));
        assert!(all[0].more, "{more}");
    }
    let (all, _) = parse(&format!("## A\n1. {}\n", "é".repeat(MAX_TEXT + 1)));
    assert_eq!(all[0].steps[0].chars().count(), MAX_TEXT);
    assert!(all[0].more);
    let (all, _) = parse(&format!("## A\n{}", "1. x\n".repeat(MAX_STEPS + 1)));
    assert_eq!((all[0].steps.len(), all[0].more), (MAX_STEPS, true));
    let (all, more) = parse(&"## A\n".repeat(MAX_FLOWS + 1));
    assert_eq!((all.len(), more), (MAX_FLOWS, true));
}

#[test]
fn the_template_is_a_flow_with_everything_missing() {
    let (all, _) = parse(include_str!("flows_template.md"));
    assert_eq!(all.len(), 1);
    let f = &all[0];
    assert!(f.who.is_none() && f.goal.is_none() && f.steps.is_empty() && !f.more);
}

#[test]
fn a_project_without_the_files_says_so() {
    let f = fix();
    let r = read(f.data.path(), &f.p);
    assert!(!r.flows.found && r.changes.is_empty() && r.unread.is_none());
    f.put(FLOWS, "## A\n");
    assert!(read(f.data.path(), &f.p).flows.found);
}

#[test]
fn screens_belong_to_the_item_that_names_their_folder() {
    let f = fix();
    for item in ["CA10", "CA2", "HD-1", "notes", "P1", "ca3"] {
        f.put(&format!("{SCREENS}/{item}/a.png"), png_of(2, 2, ""));
    }
    f.put(&format!("{SCREENS}/.DS_Store"), "x");
    let r = read(f.data.path(), &f.p);
    let ids: Vec<_> = r.changes.iter().map(|c| c.item.as_str()).collect();
    assert_eq!(ids, ["CA2", "CA10", "HD-1"]);
    assert_eq!(r.others, 3);
    for item in ["../CA2", "CA2/..", "notes", "", "CA2/../CA10"] {
        assert!(screens(f.data.path(), &f.p, item).is_err(), "{item}");
        assert!(withdraw(f.data.path(), &f.p, item, NOW).is_err(), "{item}");
    }
}

#[test]
fn only_png_files_within_the_limits_are_shown() {
    let f = fix();
    let at = |n: &str| format!("{SCREENS}/CA2/{n}");
    f.put(&at("a.png"), png_of(2, 2, "x"));
    assert!(f.screens("CA2").digest.is_some());
    f.put(&at("b.svg"), "<svg/>");
    f.put(&at("c.png"), "<html>");
    f.put(&at("d.png"), png_of(MAX_SIDE + 1, 1, ""));
    f.put(&at("e.png"), png_of(10_000, 10_000, ""));
    let mut big = png_of(2, 2, "");
    big.resize(MAX_IMAGE_BYTES as usize + 1, 0);
    f.put(&at("f.png"), big);
    f.put(&at("g.png"), png_of(0, 1, ""));
    f.put(&at("h.png/x"), "a folder");
    f.put(&at(".DS_Store"), "x");
    use Skip::*;
    let want = [
        NotPng, NotPng, TooLarge, TooLarge, TooLarge, NotPng, Unreadable,
    ];
    let got = f.skipped("CA2");
    assert_eq!(got.iter().map(|s| s.1).collect::<Vec<_>>(), want);
    let s = f.screens("CA2");
    assert_eq!(s.images.len(), 1);
    assert!(s.images[0]
        .src
        .starts_with("data:image/png;base64,iVBORw0KGgo"));
    // not all of it can be seen, so there is nothing to approve
    assert_eq!(s.digest, None);
}

#[test]
fn an_image_that_is_cut_off_is_not_shown() {
    let whole = png_of(2, 2, "pixels");
    assert_eq!(png(&whole), Ok(4));
    for n in 0..whole.len() {
        assert_eq!(png(&whole[..n]), Err(Skip::NotPng), "{n}");
    }
    let mut odd = whole.clone();
    odd[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(png(&odd), Err(Skip::NotPng));
    let mut moving = whole.clone();
    moving.splice(33..33, *b"\0\0\0\0acTL\0\0\0\0");
    assert_eq!(png(&moving), Err(Skip::NotPng));
}

#[test]
fn too_many_images_or_files_are_said() {
    let f = fix();
    for n in 0..=MAX_IMAGES {
        f.put(&format!("{SCREENS}/CA2/{n:02}.png"), png_of(2, 2, ""));
    }
    assert_eq!(f.skipped("CA2"), [("10.png".into(), Skip::TooMany)]);
    for n in 0..=MAX_ENTRIES {
        f.put(&format!("{SCREENS}/CA3/{n}.txt"), "");
    }
    assert!(screens(f.data.path(), &f.p, "CA3").is_err());
}

#[cfg(unix)]
#[test]
fn no_link_is_followed() {
    use std::os::unix::fs::symlink;
    let f = fix();
    let out = tempfile::tempdir().unwrap();
    fs::create_dir(out.path().join("CA2")).unwrap();
    fs::write(out.path().join("CA2/a.png"), png_of(2, 2, "secret")).unwrap();
    fs::write(out.path().join("FLOWS.md"), "## Secret\n").unwrap();
    let root = f.dir.path();
    // the file
    f.put(&format!("{SCREENS}/CA1/b.txt"), "");
    symlink(
        out.path().join("CA2/a.png"),
        root.join(SCREENS).join("CA1/a.png"),
    )
    .unwrap();
    assert_eq!(f.skipped("CA1")[0], ("a.png".into(), Skip::Link));
    assert!(f.screens("CA1").images.is_empty());
    // the folder of a change
    symlink(out.path().join("CA2"), root.join(SCREENS).join("CA2")).unwrap();
    assert!(screens(f.data.path(), &f.p, "CA2").is_err());
    symlink(out.path().join("FLOWS.md"), root.join(FLOWS)).unwrap();
    let r = read(f.data.path(), &f.p);
    assert_eq!(
        (r.flows.unread, r.flows.flows.len()),
        (Some(Unread::Link), 0)
    );
    // the folder of all
    fs::remove_dir_all(root.join(SCREENS)).unwrap();
    symlink(out.path(), root.join(SCREENS)).unwrap();
    let r = read(f.data.path(), &f.p);
    assert_eq!((r.unread, r.changes.len()), (Some(Unread::Link), 0));
}

#[test]
fn an_approval_holds_only_for_the_screens_as_they_were() {
    let f = fix();
    let a = format!("{SCREENS}/CA2/a.png");
    f.put(&a, png_of(2, 2, "one"));
    f.put(&format!("{SCREENS}/CA3/a.png"), png_of(2, 2, "one"));
    assert_eq!(f.state("CA2"), State::Open);
    f.approve("CA2").unwrap();
    assert_eq!(
        (f.state("CA2"), f.state("CA3")),
        (State::Approved, State::Open)
    );
    // another content, one more, another name, one that cannot be shown
    f.put(&a, png_of(2, 2, "two"));
    assert_eq!(f.state("CA2"), State::Changed);
    f.put(&a, png_of(2, 2, "one"));
    assert_eq!(f.state("CA2"), State::Approved);
    for other in ["b.png", "b.txt"] {
        let other = format!("{SCREENS}/CA2/{other}");
        f.put(&other, png_of(2, 2, "one"));
        assert_eq!(f.state("CA2"), State::Changed);
        fs::remove_file(f.dir.path().join(other)).unwrap();
    }
    let (from, to) = (f.dir.path().join(&a), f.dir.path().join(SCREENS));
    fs::rename(from, to.join("CA2/c.png")).unwrap();
    assert_eq!(f.state("CA2"), State::Changed);
    withdraw(f.data.path(), &f.p, "CA2", NOW).unwrap();
    assert_eq!(f.state("CA2"), State::Open);
}

#[test]
fn the_images_of_a_change_have_a_limit_together() {
    let f = fix();
    for n in ["a", "b", "c"] {
        f.put(&format!("{SCREENS}/CA2/{n}.png"), png_of(8000, 5000, ""));
    }
    assert_eq!(f.skipped("CA2"), [("c.png".into(), Skip::TooLarge)]);
}

#[test]
fn a_withdrawal_holds_also_when_git_does_not_name_the_repository() {
    let f = fix();
    let git = |args: &[&str]| {
        let mut run = std::process::Command::new("git");
        let run = run.args(["-C", &f.p.path]).args(args).status();
        assert!(run.unwrap().success());
    };
    f.put(&format!("{SCREENS}/CA2/a.png"), png_of(2, 2, "one"));
    git(&["init", "-q"]);
    let url = "https://github.com/o/r.git";
    git(&["config", "remote.origin.url", url]);
    f.approve("CA2").unwrap();
    git(&["config", "--unset", "remote.origin.url"]);
    withdraw(f.data.path(), &f.p, "CA2", NOW).unwrap();
    git(&["config", "remote.origin.url", url]);
    assert_eq!(f.state("CA2"), State::Open);
    // what another repository in this folder approved is not this one's
    f.approve("CA2").unwrap();
    git(&[
        "config",
        "remote.origin.url",
        "https://github.com/o/other.git",
    ]);
    assert_eq!(f.state("CA2"), State::Open);
}

#[test]
fn what_changed_since_it_was_shown_is_not_approved() {
    let f = fix();
    let a = format!("{SCREENS}/CA2/a.png");
    f.put(&a, png_of(2, 2, "one"));
    let seen = f.screens("CA2").digest.unwrap();
    f.put(&a, png_of(2, 2, "two"));
    assert!(approve(f.data.path(), &f.p, "CA2", &seen, NOW).is_err());
    assert!(!f.record().exists());
}

#[test]
fn each_step_is_one_line_of_the_record_and_the_project_stays_as_it_is() {
    let f = fix();
    f.put(&format!("{SCREENS}/CA2/a.png"), png_of(2, 2, "one"));
    withdraw(f.data.path(), &f.p, "CA2", NOW).unwrap();
    f.approve("CA2").unwrap();
    f.approve("CA2").unwrap();
    withdraw(f.data.path(), &f.p, "CA2", NOW).unwrap();
    let text = fs::read_to_string(f.record()).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.contains("\"kind\":\"screens\"") && !text.contains("a.png"));
    let log = record::log_of(f.data.path(), &f.p).unwrap();
    assert_eq!(
        (log.events.len(), log.unknown, log.damaged.len()),
        (2, 0, 0)
    );
    let left: Vec<_> = fs::read_dir(f.dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1);
    assert_eq!(
        names(f.dir.path(), &format!("{SCREENS}/CA2")).unwrap(),
        ["a.png"]
    );
}

#[cfg(unix)]
#[test]
fn a_record_that_is_a_link_is_not_read_or_written() {
    let f = fix();
    f.put(&format!("{SCREENS}/CA2/a.png"), png_of(2, 2, "one"));
    let out = f.data.path().join("elsewhere");
    fs::write(&out, "").unwrap();
    fs::create_dir_all(f.record().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&out, f.record()).unwrap();
    assert!(f.approve("CA2").is_err());
    assert_eq!(fs::read_to_string(&out).unwrap(), "");
    assert_eq!(f.state("CA2"), State::Unknown);
}

#[test]
fn base64_is_as_in_the_standard() {
    for (from, to) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(from.as_bytes()), to);
    }
    assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
}
