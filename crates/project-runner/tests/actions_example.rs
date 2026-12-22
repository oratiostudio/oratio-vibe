//! Runs the shell steps of `docs/examples/agent-queue.yml` with `bash`, a fake `gh` and throwaway
//! repositories. It does not run the workflow: GitHub, the actions and the agent are not involved.

#![cfg(unix)]

use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use yaml_rust2::{Yaml, YamlLoader};

const ROW: &str = "- [ ] X1 Add a greeting";

fn workflow() -> Yaml {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/agent-queue.yml");
    YamlLoader::load_from_str(&fs::read_to_string(path).unwrap())
        .unwrap()
        .remove(0)
}

fn script(job: &str, step: &str) -> String {
    workflow()["jobs"][job]["steps"]
        .as_vec()
        .unwrap()
        .iter()
        .find(|s| s["name"].as_str() == Some(step))
        .and_then(|s| s["run"].as_str())
        .unwrap()
        .to_string()
}

fn tool(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct Sandbox {
    _root: tempfile::TempDir,
    bin: PathBuf,
    work: PathBuf,
    temp: PathBuf,
}

impl Sandbox {
    fn new() -> Sandbox {
        let root = tempfile::tempdir().unwrap();
        let [bin, work, temp] = ["bin", "work", "temp"].map(|n| {
            let p = root.path().join(n);
            fs::create_dir(&p).unwrap();
            p
        });
        tool(
            &bin,
            "gh",
            r#"case "$*" in
  *check-runs*) printf '%s' "$CHECK_RUNS" ;;
  *matching-refs*) printf '%s' "$REFS" ;;
  *commits/*) echo 0123abc ;;
  "pr list"*) echo "${OPEN_PRS:-0}" ;;
  *) : ;;
esac"#,
        );
        tool(&bin, "sleep", ":");
        let has = Command::new("sh")
            .args(["-c", "command -v sha256sum"])
            .output()
            .unwrap();
        if !has.status.success() {
            tool(&bin, "sha256sum", "exec shasum -a 256 \"$@\"");
        }
        Sandbox {
            _root: root,
            bin,
            work,
            temp,
        }
    }

    fn command(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        let path = std::env::var("PATH").unwrap_or_default();
        c.current_dir(&self.work)
            .env("PATH", format!("{}:{path}", self.bin.display()))
            .env("HOME", &self.temp)
            .env("RUNNER_TEMP", &self.temp)
            .env("GITHUB_OUTPUT", self.temp.join("output"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("REPO", "owner/repo")
            .env("BRANCH", "main")
            .env("BASE_BRANCH", "main")
            .env("CHECK_RUNS", "")
            .env("REFS", "");
        c
    }

    /// A step, run as GitHub runs a `run:` block.
    fn run(&self, job: &str, step: &str, env: &[(&str, &str)]) -> Output {
        fs::write(self.temp.join("step.sh"), script(job, step)).unwrap();
        self.command("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail"])
            .arg(self.temp.join("step.sh"))
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let out = self
            .command("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out));
        String::from_utf8(out.stdout).unwrap()
    }

    fn output(&self) -> String {
        fs::read_to_string(self.temp.join("output")).unwrap_or_default()
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn hash(row: &str) -> String {
    Sha256::digest(row.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn pick(queue: &str, roadmap: &str, env: &[(&str, &str)]) -> (Output, String) {
    let s = Sandbox::new();
    fs::create_dir(s.work.join(".github")).unwrap();
    fs::write(s.work.join(".github/agent-queue.txt"), queue).unwrap();
    fs::write(s.work.join("ROADMAP.md"), roadmap).unwrap();
    let out = s.run("next", "Pick the next approved item", env);
    let output = s.output();
    (out, output)
}

#[test]
fn the_next_item_is_picked_however_the_queue_file_ends() {
    let line = format!("X1 {}", hash(ROW));
    let roadmap = format!("{ROW}\r\n");
    for queue in [
        format!("{line}\n"),
        line.clone(),
        format!("# approved\r\n\r\n{line}\r\n"),
        format!("\n{line}\r"),
    ] {
        let (out, output) = pick(&queue, &roadmap, &[]);
        assert!(out.status.success(), "{queue:?}: {}", text(&out));
        assert_eq!(output, format!("id=X1\nrow={ROW}\n"), "{queue:?}");
    }
}

#[test]
fn nothing_is_picked_when_the_item_is_not_free() {
    let queue = format!("X1 {}\n", hash(ROW));
    let done = ROW.replace("[ ]", "[x]");
    for (roadmap, env, ok) in [
        (done.as_str(), ("REFS", ""), true),
        (ROW, ("OPEN_PRS", "1"), true),
        (ROW, ("REFS", "refs/heads/queue/X1"), false),
        ("- [ ] X1 Something else", ("REFS", ""), false),
    ] {
        let (out, output) = pick(&queue, roadmap, &[env]);
        assert_eq!(
            out.status.success(),
            ok,
            "{roadmap} {env:?}: {}",
            text(&out)
        );
        assert_eq!(output, "", "{roadmap} {env:?}");
    }
}

#[test]
fn only_a_successful_check_is_green() {
    for (runs, green) in [
        ("success", true),
        ("success\nsuccess", true),
        ("success\nfailure", false),
        ("pending\nsuccess", false),
        ("skipped", false),
        ("", false),
    ] {
        let s = Sandbox::new();
        let out = s.run(
            "next",
            "Wait for the default branch to be green",
            &[("REQUIRED_CHECKS", "ci\n"), ("CHECK_RUNS", runs)],
        );
        assert_eq!(out.status.success(), green, "{runs:?}: {}", text(&out));
        assert_eq!(s.output() == "sha=0123abc\n", green, "{runs:?}");
    }
}

/// Runs the publish step on a patch that writes `file`. Returns whether it succeeded and the
/// tracker on the pushed branch.
fn publish(file: &str) -> (bool, Option<String>) {
    let s = Sandbox::new();
    s.git(&["init", "-q", "--bare", "../origin.git"]);
    s.git(&["init", "-q"]);
    fs::write(s.work.join("ROADMAP.md"), format!("{ROW}\n")).unwrap();
    s.git(&["add", "-A"]);
    s.git(&["commit", "-q", "-m", "base"]);
    s.git(&["remote", "add", "origin", "../origin.git"]);

    let path = s.work.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "hello\n").unwrap();
    s.git(&["add", "-A"]);
    let patch = s.git(&["diff", "--cached", "--binary", "HEAD"]);
    s.git(&["reset", "-q", "--hard"]);
    fs::create_dir(s.temp.join("change")).unwrap();
    fs::write(s.temp.join("change/change.patch"), patch).unwrap();

    let out = s.run(
        "publish",
        "Check the patch, then push a branch and open the pull request",
        &[("ID", "X1"), ("ROW", ROW)],
    );
    let refs = s.git(&["ls-remote", "origin", "refs/heads/queue/X1"]);
    let tracker = (!refs.is_empty())
        .then(|| s.git(&["--git-dir=../origin.git", "show", "queue/X1:ROADMAP.md"]));
    (out.status.success(), tracker)
}

#[test]
fn an_ordinary_change_is_pushed_with_its_row_ticked() {
    let done = format!("{}\n", ROW.replace("[ ]", "[x]"));
    assert_eq!(publish("src/greeting.txt"), (true, Some(done)));
}

#[test]
fn a_change_to_a_protected_file_is_not_pushed() {
    for file in [
        ".github/workflows/x.yml",
        "prompts/dev-lead.md",
        "AGENTS.md",
        "sub/CLAUDE.md",
        ".claude/settings.json",
        "CODEOWNERS",
        "docs/CODEOWNERS",
    ] {
        assert_eq!(publish(file), (false, None), "{file}");
    }
}
