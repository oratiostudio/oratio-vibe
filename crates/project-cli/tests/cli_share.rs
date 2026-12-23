//! "Share private items" (spec 8.3) through the real command line: a private, an unknown and a public fixture repository,
//! with the switch off, on, missing and malformed. Nothing the owner has not shared may reach any command's output.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Fx {
    _t: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    privy: PathBuf,
    unk: PathBuf,
}

fn repo(root: &Path, name: &str, manifest: Option<&str>, roadmap: &str, ledger: &str) -> PathBuf {
    let p = root.join(name);
    std::fs::create_dir_all(p.join(".git")).unwrap();
    if let Some(m) = manifest {
        std::fs::create_dir_all(p.join(".agentic")).unwrap();
        std::fs::write(p.join(".agentic/project.toml"), m).unwrap();
    }
    std::fs::write(p.join("ROADMAP.md"), roadmap).unwrap();
    std::fs::write(p.join("A_RUN.md"), format!("Status: running\n\n| Item | Status | PR | Note |\n|---|---|---|---|\n| {ledger} item | merged | #4 | {ledger}NOTE |\n")).unwrap();
    p
}

/// A row long enough to be shortened, with `tail` past the cut.
fn long_row(tail: &str) -> String {
    format!("- [ ] {}{tail}\n", "filler ".repeat(40))
}

fn fixture() -> Fx {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("repos");
    repo(&root, "pubrepo", Some("schema = 1\norg = \"acme\"\nvisibility = \"public\"\n[[links]]\nto = \"acme/privrepo\"\ntype = \"depends-on\"\nwhat = \"build\"\n"), &format!("# Roadmap\n- [ ] Q1 P1 PUBLICPLAN open work\n- [ ] PUBLICSECOND more\n{}", long_row("PUBLICTAIL")), "PUBLIC");
    let privy = repo(&root, "privrepo", Some("schema = 1\norg = \"acme\"\nvisibility = \"private\"\n"), &format!("# Roadmap\n- [ ] Q7 P1 SECRETPLAN first\n- [ ] SECRETPLAN second\n- [ ] SECRETPLAN depends on pubrepo: PUBLICPLAN\n{}", long_row("SECRETTAIL")), "SECRET");
    let unk = repo(
        &root,
        "unkrepo",
        None,
        "# Roadmap\n- [ ] Q3 SECRETUNK plan\n",
        "SECRET",
    );
    let (privy, unk) = (
        std::fs::canonicalize(privy).unwrap(),
        std::fs::canonicalize(unk).unwrap(),
    );
    let data = t.path().join("data");
    Fx {
        root,
        data,
        privy,
        unk,
        _t: t,
    }
}

fn cli(f: &Fx, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_project-cli"))
        .args(args)
        .env("PROJECT_EXPLORER_DATA", &f.data)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Every command that prints repository content, for the whole root and for each repository.
fn all_output(f: &Fx) -> String {
    let root = f.root.to_str().unwrap();
    let mut out = String::new();
    for args in [
        vec!["scan", root, "--json", "--no-gh"],
        vec!["scan", root, "--no-gh"],
        vec!["queue", root, "--json", "--no-gh"],
        vec!["queue", root, "--no-gh"],
        vec!["org", "acme", "--root", root, "--json", "--no-gh"],
        vec!["org", "acme", "--root", root, "--no-gh"],
        vec!["org", "--root", root, "--no-gh"],
        vec!["deps", "--root", root, "--json", "--no-gh"],
        vec!["deps", "pubrepo", "--root", root, "--no-gh"],
        vec!["deps", "privrepo", "--root", root, "--json", "--no-gh"],
    ] {
        out += &cli(f, &args);
    }
    for name in ["pubrepo", "privrepo", "unkrepo"] {
        let file = f.root.join(name).join("A_RUN.md");
        out += &cli(f, &["ledger", file.to_str().unwrap(), "--json", "--no-gh"]);
        out += &cli(f, &["ledger", file.to_str().unwrap(), "--no-gh"]);
    }
    // the long form of a shortened row is for the app's window only, whatever is shared
    for s in ["PUBLICTAIL", "SECRETTAIL", "fullText"] {
        assert!(!out.contains(s), "{s} left the app:\n{out}");
    }
    assert!(out.contains("filler filler"), "the long rows were read");
    out
}

const SECRETS: [&str; 4] = ["SECRETPLAN", "SECRETUNK", "SECRETNOTE", "SECRET item"];

fn assert_withheld(out: &str, why: &str) {
    for s in SECRETS {
        assert!(!out.contains(s), "{why}: {s} leaked:\n{out}");
    }
    for s in [
        "PUBLICPLAN",
        "PUBLICSECOND",
        "PUBLICNOTE",
        "Q7",
        "Q3",
        "ROADMAP.md:",
    ] {
        assert!(out.contains(s), "{why}: {s} should be there:\n{out}");
    }
}

#[test]
fn private_and_unknown_text_stays_out_of_every_command_unless_shared() {
    let f = fixture();
    assert_withheld(&all_output(&f), "no setting file");

    project_core::exposure::set_share(&f.data, f.privy.to_str().unwrap(), true).unwrap();
    let one = all_output(&f);
    assert!(
        one.contains("SECRETPLAN") && one.contains("SECRETNOTE"),
        "shared repository shows its text"
    );
    assert!(
        !one.contains("SECRETUNK"),
        "the unknown repository is not shared by that"
    );

    project_core::exposure::set_share(&f.data, f.unk.to_str().unwrap(), true).unwrap();
    let both = all_output(&f);
    assert!(both.contains("SECRETPLAN") && both.contains("SECRETUNK"));

    std::fs::write(project_core::exposure::share_file(&f.data), "{broken").unwrap();
    assert_withheld(&all_output(&f), "malformed setting file");

    // turned off again
    std::fs::write(project_core::exposure::share_file(&f.data), "[]").unwrap();
    assert_withheld(&all_output(&f), "empty list");
}

#[test]
fn the_cost_switch_does_not_open_item_text() {
    let f = fixture();
    project_core::exposure::set(&f.data, f.privy.to_str().unwrap(), true).unwrap();
    assert_withheld(&all_output(&f), "only the cost switch is on");
}
