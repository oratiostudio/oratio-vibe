//! Claude Code in headless mode: `claude -p` with streamed JSON.
//!
//! Flags were checked against `claude --help` of version 2.1.345 and the documentation at
//! code.claude.com (headless, permissions, settings reference, sandboxing); no session was run. An
//! older version than [`MIN_VERSION`] is refused before a turn: it would not limit what a shell
//! command reads in the home folder.
//!
//! The agent gets a shell only where the tool has a sandbox for it. On Windows it has none, and a
//! rule such as `Bash(git log *)` also matches `--output=<any file>`, so there the agent edits files
//! and nothing else: it cannot commit, and the runner has to.
//!
//! A job without [`JobSpec::shell`] gets no shell on any platform. The merge loop asks for that: Claude
//! Code runs some read-only commands, such as `ls` and `cat`, with no allow rule, so a shell cannot be
//! held to a list of commands.
//!
//! The command goes to the program directly, never through a shell. The prompt goes to standard
//! input, so no tracker text is ever an argument. The environment is built from a short list, so no
//! token or key of the runner's reaches the agent; the agent uses its own CLI login.

pub use super::common::Bounds;
use super::common::{self, isolate, prompt, resolved, Lines};
use super::stream::Parser;
use super::*;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Instant;

/// `blockReadsOutsideWorkingDirectories` needs this version.
const MIN_VERSION: (u32, u32, u32) = (2, 1, 257);
const VERSION_WAIT: Duration = Duration::from_secs(30);
const FILE_ONLY_TOOLS: &str = "Read,Edit,Write,Glob,Grep";
const SHELL_TOOLS: &str = "Read,Edit,Write,Glob,Grep,Bash";
/// Editing. Reading inside the worktree needs no rule.
const ALLOW_FILES: [&str; 2] = ["Edit", "Write"];
/// The git commands a job needs. Only the sandbox limits the files their options reach.
const ALLOW_GIT: [&str; 5] = [
    "Bash(git status *)",
    "Bash(git diff *)",
    "Bash(git log *)",
    "Bash(git add *)",
    "Bash(git commit *)",
];
const DENY: [&str; 6] = [
    "WebFetch",
    "WebSearch",
    "Bash(git push *)",
    "Bash(git config *)",
    "Bash(git remote *)",
    "Bash(gh *)",
];
/// Shells, interpreters and wrappers that run whatever follows them, and programs that reach out.
/// This catches an owner's slip. It is not a boundary: a build or test command runs the repository's
/// code whatever it is called, which the containment warning says.
const REFUSED_PROGRAMS: &[&str] = &[
    "ash",
    "bash",
    "busybox",
    "cmd",
    "csh",
    "curl",
    "dash",
    "deno",
    "env",
    "eval",
    "exec",
    "find",
    "fish",
    "gh",
    "git",
    "ksh",
    "lua",
    "nice",
    "node",
    "nohup",
    "npx",
    "perl",
    "php",
    "powershell",
    "pwsh",
    "python",
    "ruby",
    "sh",
    "ssh",
    "stdbuf",
    "sudo",
    "tcsh",
    "time",
    "timeout",
    "wget",
    "xargs",
    "zsh",
    "setsid",
];
/// Variables passed on. None of them holds a secret.
const PASSED: [&str; 26] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TMPDIR",
    "CLAUDE_CONFIG_DIR",
    // Windows
    "SystemRoot",
    "SystemDrive",
    "WINDIR",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "PATHEXT",
    "COMSPEC",
    "ProgramData",
    "ProgramFiles",
    "NUMBER_OF_PROCESSORS",
];
/// Credential places under the home folder. All are listed here: the tool's own default list is
/// turned off on Linux by the environment scrub.
const SECRET_PLACES: &[&str] = &[
    ".ssh",
    ".aws",
    ".azure",
    ".config/gcloud",
    ".config/gh",
    "AppData/Roaming/GitHub CLI",
    ".config/git/credentials",
    ".netrc",
    "_netrc",
    ".git-credentials",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".gem/credentials",
    ".m2/settings.xml",
    ".gradle/gradle.properties",
    ".docker/config.json",
    ".kube",
    ".gnupg",
    ".okta",
    ".vault-token",
    ".terraformrc",
    ".terraform.d/credentials.tfrc.json",
    ".claude.json",
    ".claude/.credentials.json",
    "Library/Keychains",
];

#[derive(Debug, Clone)]
pub struct ClaudeAdapter {
    program: PathBuf,
    pub bounds: Bounds,
}

impl ClaudeAdapter {
    /// `program` is the full path of the `claude` executable.
    pub fn new(program: PathBuf) -> ClaudeAdapter {
        ClaudeAdapter {
            program,
            bounds: Bounds::default(),
        }
    }
}

impl Adapter for ClaudeAdapter {
    fn name(&self) -> &'static str {
        "claude-code"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            usage: true,
            live_usage: true,
            estimated_cost: true,
            // `--max-budget-usd`. Version 2.1.345 lists no turn limit.
            dollar_limit: true,
            turn_limit: false,
            tool_allowlist: true,
            sandbox: cfg!(not(windows)),
        }
    }

    fn containment(&self) -> Containment {
        let sandbox = self.capabilities().sandbox;
        if !sandbox {
            return no_shell();
        }
        let mut gaps = vec![
            "the Bash sandbox is not a security boundary",
            "the allowed git commands can read any file the sandbox does not hide",
            "the system keychain is not hidden from it",
        ];
        gaps.push("an allowed build or test command runs the repository's code");
        Containment { sandbox, gaps }
    }

    fn run(
        &self,
        job: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, Error> {
        let prompt = prompt(job, commit_line(self.shell(job)))?;
        let mut command = self.command(job)?;
        let containment = if job.shell {
            self.containment()
        } else {
            no_shell()
        };
        if let Some(warning) = containment.warning() {
            if !job.accept_not_contained {
                return Err(Error::NotContained(warning));
            }
        }
        isolate(job).map_err(|e| Error::Spawn(format!("the job's settings folder: {e}")))?;
        self.check_version(job)?;
        if stop.is_stopped() {
            return Err(Error::Invalid("it was stopped before it started"));
        }
        let mut roots = vec![job.worktree.clone()];
        roots.extend(fs::canonicalize(&job.worktree));
        let started = Instant::now();
        let mut running = common::spawn(&mut command)?;
        let mut parser = Parser::new(roots);
        let watched = common::watch(
            &mut running,
            prompt,
            &mut parser,
            self.bounds,
            job.timeouts,
            stop,
            started,
            sink,
        );
        let result = parser.result.as_ref().map(|r| (r.success, r.limit_hit));
        Ok(Report {
            outcome: common::outcome(&watched, &parser, self.bounds, parser.initialised, result),
            session_id: parser.session_id.clone(),
            usage: parser.usage(),
            estimated_usd: parser.result.as_ref().and_then(|r| r.usd),
            duration: started.elapsed(),
            turns: parser.turns(),
            steps: parser.steps,
            unread_lines: parser.bad_lines + watched.long_lines,
        })
    }
}

impl Lines for Parser {
    fn line(&mut self, line: &[u8], out: &mut Vec<AgentEvent>) {
        Parser::line(self, line, out)
    }
    fn unsafe_start(&self) -> bool {
        self.unsafe_start
    }
    fn bad_lines(&self) -> u64 {
        self.bad_lines
    }
    fn finished(&self) -> bool {
        self.result.is_some()
    }
}

/// What is left open for a job with no shell: no command of the repository's runs during the turn.
fn no_shell() -> Containment {
    Containment {
        sandbox: false,
        gaps: vec!["there is no shell and no OS sandbox, only the tool's own file permissions"],
    }
}

impl ClaudeAdapter {
    /// Whether this job's agent gets a shell.
    fn shell(&self, job: &JobSpec) -> bool {
        job.shell && self.capabilities().sandbox
    }

    /// Asks the program for its version, with the job's environment, a time limit and a size cap.
    fn check_version(&self, job: &JobSpec) -> Result<(), Error> {
        let mut command = Command::new(&self.program);
        command
            .arg("--version")
            .current_dir(&job.worktree)
            .env_clear()
            .envs(environment(job))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut running = common::spawn(&mut command)?;
        let stdout = running.child().stdout.take();
        let (send, text) = sync_channel(1);
        if let Some(stdout) = stdout {
            thread::spawn(move || {
                let mut text = String::new();
                let _ = stdout.take(4096).read_to_string(&mut text);
                let _ = send.send(text);
            });
        }
        let found = text.recv_timeout(VERSION_WAIT).ok();
        match found.as_deref().and_then(version) {
            Some(v) if v >= MIN_VERSION => Ok(()),
            _ => Err(Error::Invalid(
                "the agent is older than 2.1.257, or did not say its version",
            )),
        }
    }

    fn command(&self, job: &JobSpec) -> Result<Command, Error> {
        let bad = Error::Invalid;
        common::check_job(&self.program, job)?;
        let shell = self.shell(job);
        let allow = allow_rules(shell, &job.allow_commands)?;

        let mut command = Command::new(&self.program);
        command.args([
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            // No project, user or local settings, so none of their hooks or allow rules.
            "--restricted",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-chrome",
            "--permission-mode",
            "dontAsk",
            "--permission-prompts",
            "none",
            "--tools",
            if shell { SHELL_TOOLS } else { FILE_ONLY_TOOLS },
        ]);
        command.arg("--allowedTools").arg(allow.join(","));
        let config = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        command
            .arg("--settings")
            .arg(settings(job, shell, config.as_deref()));
        if let Some(model) = &job.model {
            common::check_model(model)?;
            command.arg("--model").arg(model);
        }
        if let Some(usd) = job.max_usd {
            if !usd.is_finite() || usd <= 0.0 {
                return Err(bad("the dollar limit must be above zero"));
            }
            command.arg("--max-budget-usd").arg(format!("{usd:.2}"));
        }
        command
            .current_dir(&job.worktree)
            .env_clear()
            .envs(environment(job))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(command)
    }
}

/// The permission rules. Without a sandbox there is no shell, so a job that needs a command is
/// refused rather than run without it.
fn allow_rules(shell: bool, commands: &[String]) -> Result<Vec<String>, Error> {
    let mut allow: Vec<String> = ALLOW_FILES.iter().map(|s| s.to_string()).collect();
    if !shell {
        return if commands.is_empty() {
            Ok(allow)
        } else {
            Err(Error::Invalid(
                "no command can be allowed where there is no shell",
            ))
        };
    }
    allow.extend(ALLOW_GIT.iter().map(|s| s.to_string()));
    for c in commands {
        if !plain_command(c) {
            return Err(Error::Invalid("an allowed command is not a plain command"));
        }
        allow.push(format!("Bash({c})"));
    }
    Ok(allow)
}

/// The first `x.y.z` of `claude --version`.
fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split_whitespace().next()?.split('.');
    let mut next = || parts.next()?.parse().ok();
    Some((next()?, next()?, next()?))
}

/// The path as given and, when it differs, resolved: a rule must match both.
fn spellings(p: &Path) -> Vec<PathBuf> {
    let mut all = vec![p.to_path_buf()];
    let real = resolved(p);
    if real != p {
        all.push(real);
    }
    all
}

/// `program arguments`, optionally ending in ` *`. No quotes, commas, parentheses or shell syntax.
fn plain_command(c: &str) -> bool {
    let body = c.strip_suffix(" *").unwrap_or(c);
    let program = body.split(' ').next().unwrap_or_default();
    let name = program.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    c.len() <= 200
        && program.starts_with(|ch: char| ch.is_ascii_alphanumeric())
        && !program.contains(['/', '='])
        // `python3.12` is `python`.
        && !REFUSED_PROGRAMS.contains(&name)
        && !REFUSED_PROGRAMS.contains(&name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
        && !body.ends_with(' ')
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._:=/@+-".contains(&b))
}

fn commit_line(shell: bool) -> &'static str {
    if shell {
        "Commit your work here. Do not push, open a pull request or merge: the runner does that."
    } else {
        "You have no shell here: leave your changes in the files. The runner commits, pushes and opens the pull request."
    }
}

/// A rule path: `//` then the path from the root, a Windows drive as its first folder.
fn rule_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut s = s
        .trim_start_matches("//?/")
        .trim_end_matches('/')
        .to_string();
    if s.as_bytes().get(1) == Some(&b':') {
        s = format!("{}{}", s[..1].to_ascii_lowercase(), &s[2..]);
    }
    format!("//{}", s.trim_start_matches('/'))
}

/// The settings given on the command line, which `--restricted` still applies.
fn settings(job: &JobSpec, sandbox: bool, config_dir: Option<&Path>) -> String {
    let mut deny: Vec<String> = DENY.iter().map(|s| s.to_string()).collect();
    if !sandbox {
        deny.extend(["Bash", "PowerShell"].map(String::from));
    }
    for place in SECRET_PLACES {
        deny.push(format!("Read(~/{place})"));
        deny.push(format!("Read(~/{place}/**)"));
    }
    let mut folders: Vec<PathBuf> = job.deny_read.iter().flat_map(|p| spellings(p)).collect();
    // A moved configuration folder holds the sign-in file instead of `~/.claude`.
    if let Some(dir) = config_dir.filter(|d| d.is_absolute()) {
        for name in [".credentials.json", ".claude.json"] {
            folders.extend(spellings(&dir.join(name)));
        }
    }
    for folder in &folders {
        deny.push(format!("Read({})", rule_path(folder)));
        deny.push(format!("Read({}/**)", rule_path(folder)));
    }
    let mut v = serde_json::json!({
        "disableAllHooks": true,
        "permissions": { "deny": deny, "blockReadsOutsideWorkingDirectories": true },
    });
    if sandbox {
        let text = |p: &PathBuf| p.to_string_lossy().into_owned();
        let mut hidden: Vec<String> = SECRET_PLACES.iter().map(|p| format!("~/{p}")).collect();
        hidden.extend(folders.iter().map(text));
        let scratch: Vec<String> = spellings(&job.scratch).iter().map(text).collect();
        v["sandbox"] = serde_json::json!({
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            // Otherwise a sandboxed command needs no allow rule.
            "autoAllowBashIfSandboxed": false,
            // Git has to read its settings there, and nothing in it is secret.
            "filesystem": { "denyRead": hidden, "allowRead": scratch, "denyWrite": scratch },
            "network": { "allowedDomains": [], "strictAllowlist": true },
        });
    }
    v.to_string()
}

fn environment(job: &JobSpec) -> Vec<(String, std::ffi::OsString)> {
    let mut env = common::environment(job, &PASSED);
    for k in [
        "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB",
        "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
        "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        "DISABLE_AUTOUPDATER",
    ] {
        env.push((k.to_string(), "1".into()));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::common::{isolate, within};

    #[test]
    fn a_job_without_a_shell_can_run_no_command() {
        let d = tempfile::tempdir().unwrap();
        let mut job = spec(d.path());
        job.shell = false;
        job.allow_commands = Vec::new();
        std::fs::create_dir_all(job.worktree.join(".git")).unwrap();
        let adapter = ClaudeAdapter::new(std::env::current_exe().unwrap());
        let command = adapter.command(&job).unwrap();
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag).unwrap();
            args[at + 1].clone()
        };
        assert_eq!(after("--tools"), FILE_ONLY_TOOLS);
        assert_eq!(after("--allowedTools"), "Edit,Write");
        let settings: serde_json::Value = serde_json::from_str(&after("--settings")).unwrap();
        let deny = settings["permissions"]["deny"].as_array().unwrap();
        assert!(deny.iter().any(|d| d == "Bash"));
        assert!(settings.get("sandbox").is_none());

        job.allow_commands = vec!["cargo test *".into()];
        assert!(adapter.command(&job).is_err());
    }

    #[test]
    fn only_plain_commands_can_be_allowed() {
        for ok in ["cargo test *", "npm run build", "cargo clippy -- -D *"] {
            assert!(plain_command(ok), "{ok}");
        }
        for no in [
            "",
            "*",
            "cargo*",
            "cargo test),Bash(*",
            "a,b",
            "cargo test; rm",
            "bash -c x",
            "BASH.EXE -c x",
            "git push",
            "gh pr merge",
            "./run",
            "A=1 sh",
            "cargo $(x)",
            "cargo \"x\"",
            "dash -c x",
            "ksh",
            "busybox sh",
            "setsid x",
            "nohup x",
            "timeout 1 x",
            "python x.py",
            "python3.12 -c x",
            "node -e x",
        ] {
            assert!(!plain_command(no), "{no}");
        }
    }

    fn spec(dir: &Path) -> JobSpec {
        JobSpec {
            worktree: dir.join("wt"),
            scratch: dir.join("scratch"),
            item_id: "C2".into(),
            item_text: "Do it".into(),
            tracker_file: "ROADMAP.md".into(),
            lead_prompt: "Lead.".into(),
            step: crate::state::TurnStep::Build,
            feedback: None,
            model: None,
            shell: true,
            allow_commands: Vec::new(),
            deny_read: Vec::new(),
            commit_name: "Agent".into(),
            commit_email: "agent@example.invalid".into(),
            timeouts: Timeouts {
                wall: Duration::from_secs(1),
                idle: None,
                grace: Duration::from_secs(1),
            },
            max_usd: None,
            accept_not_contained: true,
        }
    }

    #[test]
    fn without_a_sandbox_there_is_no_shell() {
        assert_eq!(allow_rules(false, &[]).unwrap(), ["Edit", "Write"]);
        assert!(allow_rules(false, &["cargo test *".into()]).is_err());
        assert!(!FILE_ONLY_TOOLS.contains("Bash"));
        assert!(allow_rules(true, &[])
            .unwrap()
            .contains(&"Bash(git commit *)".into()));
        let job = spec(&std::env::temp_dir());
        assert!(prompt(&job, commit_line(false))
            .unwrap()
            .contains("You have no shell"));
        assert!(prompt(&job, commit_line(true))
            .unwrap()
            .contains("Commit your work"));
        let v: serde_json::Value = serde_json::from_str(&settings(&job, false, None)).unwrap();
        let deny = v["permissions"]["deny"].as_array().unwrap();
        assert!(deny.iter().any(|r| r == "Bash"));
        assert!(v.get("sandbox").is_none());
    }

    #[test]
    fn credential_places_are_denied() {
        let dir = std::env::temp_dir().join("claude-config");
        let v: serde_json::Value =
            serde_json::from_str(&settings(&spec(&std::env::temp_dir()), true, Some(&dir)))
                .unwrap();
        let hidden = v["sandbox"]["filesystem"]["denyRead"].to_string();
        let deny = v["permissions"]["deny"].to_string();
        for place in [
            "~/.npmrc",
            "~/.config/git/credentials",
            "~/.cargo/credentials.toml",
            "~/.docker/config.json",
            "~/.kube",
            "~/.gnupg",
            "~/AppData/Roaming/GitHub CLI",
        ] {
            assert!(hidden.contains(place), "{place}");
            assert!(deny.contains(&format!("Read({place})")), "{place}");
        }
        let moved = rule_path(&dir.join(".credentials.json"));
        assert!(deny.contains(&format!("Read({moved})")), "{deny}");
    }

    #[test]
    fn versions_are_read() {
        assert_eq!(version("2.1.345 (Claude Code)\n"), Some((2, 1, 345)));
        assert!(version("2.1.256").unwrap() < MIN_VERSION);
        assert_eq!(version("claude"), None);
        assert_eq!(version(""), None);
    }

    #[test]
    fn a_folder_is_within_another_however_it_is_spelled() {
        let d = tempfile::tempdir().unwrap();
        let wt = d.path().join("wt");
        fs::create_dir_all(&wt).unwrap();
        assert!(within(&wt.join("new/s"), &wt));
        assert!(!within(&d.path().join("s"), &wt));
        #[cfg(unix)]
        {
            let link = d.path().join("link");
            std::os::unix::fs::symlink(&wt, &link).unwrap();
            assert!(within(&link.join("s"), &wt));
            assert!(within(&wt.join("s"), &link));
        }
        // Only where the file system ignores case.
        if d.path().join("WT").exists() {
            assert!(within(&d.path().join("WT/s"), &wt));
        }
    }

    /// Runs real git, on a repository made here, with the agent's environment.
    #[test]
    fn git_runs_no_hook_and_has_no_credential_helper() {
        let d = tempfile::tempdir().unwrap();
        let job = spec(d.path());
        fs::create_dir_all(job.worktree.join(".husky")).unwrap();
        isolate(&job).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&job.worktree)
                .env_clear()
                .envs(environment(&job))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "core.hooksPath", ".husky"]);
        git(&["config", "credential.helper", "store"]);
        let hook = job.worktree.join(".husky/pre-commit");
        fs::write(&hook, "#!/bin/sh\necho ran > hook-ran\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        assert!(!job.worktree.join("hook-ran").exists(), "the hook ran");
        assert_eq!(git(&["config", "--get", "credential.helper"]), "");
        assert_eq!(git(&["config", "--get", "core.fsmonitor"]), "false");
    }

    #[test]
    fn rule_paths_are_anchored_at_the_root() {
        assert_eq!(rule_path(Path::new("/a/b/")), "//a/b");
        assert_eq!(rule_path(Path::new(r"C:\Users\x")), "//c/Users/x");
    }
}
