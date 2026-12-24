//! Codex in its non-interactive mode: `codex exec --json`.
//!
//! **Nothing here was checked against a real Codex.** None is installed where this was written, so the
//! flags, configuration keys and event shapes are from memory of its documentation, and the tests use a
//! fake program. A flag the real tool does not know ends the turn with an error. A configuration key it
//! does not know is likely to be ignored silently, which would leave that setting at Codex's default.
//! The containment warning says so, and the job does not start without the owner's acknowledgement.
//!
//! Codex has no tool allowlist: it runs any command inside its sandbox, which is expected to limit
//! writes and the network but not reads. A job that names folders to hide is therefore refused, and so
//! is every job on Windows, where this adapter relies on no sandbox. It takes no dollar or turn limit,
//! and reports tokens only when its turn ends (see [`crate::supervise`]).
//!
//! As for Claude Code, the command goes to the program directly, the prompt goes to standard input and
//! the environment is built from a short list, so no token or key of the runner's reaches the agent.

pub use super::common::Bounds;
use super::common::{self, isolate, prompt, within, Lines};
use super::stream::{clean, number, plain_id, shown_path};
use super::*;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const MAX_ITEMS: usize = 100_000;
const MAX_STEPS_SENT: u64 = 10_000;
/// The agent cannot write the clone's `.git`, which is outside the worktree, so it is not asked to commit.
const COMMIT_LINE: &str = "Leave your changes in the files. Do not commit, push, open a pull request or merge: the runner does that.";
/// Configuration given on the command line, each as `key=value` in TOML.
const CONFIG: [&str; 8] = [
    "approval_policy=\"never\"",
    "sandbox_workspace_write.network_access=false",
    "sandbox_workspace_write.writable_roots=[]",
    "web_search=\"disabled\"",
    "mcp_servers={}",
    // The environment is already short. Codex's default filter would drop `GIT_CONFIG_KEY_*`, and with
    // them the empty credential helper and hooks folder.
    "shell_environment_policy.inherit=\"all\"",
    "shell_environment_policy.ignore_default_excludes=true",
    // A login shell reads profile files, which can export tokens.
    "allow_login_shell=false",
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
    "CODEX_HOME",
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

#[derive(Debug, Clone)]
pub struct CodexAdapter {
    program: PathBuf,
    pub bounds: Bounds,
}

impl CodexAdapter {
    /// `program` is the full path of the `codex` executable.
    pub fn new(program: PathBuf) -> CodexAdapter {
        CodexAdapter {
            program,
            bounds: Bounds::default(),
        }
    }

    fn command(&self, job: &JobSpec) -> Result<Command, Error> {
        let bad = Error::Invalid;
        common::check_job(&self.program, job)?;
        if !self.capabilities().sandbox {
            return Err(bad("Codex is not run without a sandbox, as on Windows"));
        }
        if !job.shell {
            return Err(bad("Codex cannot be run without a shell"));
        }
        if !job.deny_read.is_empty() {
            return Err(bad("Codex cannot be kept from reading the denied folders"));
        }
        if job.max_usd.is_some() {
            return Err(bad("Codex takes no dollar limit"));
        }
        // Repository files that configure the agent itself: settings, hooks and MCP servers.
        if job.worktree.join(".codex").symlink_metadata().is_ok() {
            return Err(bad("the repository has a .codex folder"));
        }
        let home = std::env::var_os("CODEX_HOME").map(PathBuf::from);
        if home.is_some_and(|h| !safe_home(&h, &job.worktree)) {
            return Err(bad("CODEX_HOME is relative or inside the worktree"));
        }
        let mut command = Command::new(&self.program);
        command.args([
            "exec",
            "--json",
            "--color",
            "never",
            // The owner's `config.toml` and command rules: hooks, MCP servers and allowances.
            "--ignore-user-config",
            "--ignore-rules",
            "--sandbox",
            "workspace-write",
        ]);
        for setting in CONFIG {
            command.args(["-c", setting]);
        }
        if let Some(model) = &job.model {
            common::check_model(model)?;
            command.args(["--model", model]);
        }
        // The prompt is read from standard input.
        command
            .arg("-")
            .current_dir(&job.worktree)
            .env_clear()
            .envs(common::environment(job, &PASSED))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(command)
    }
}

/// A relative `CODEX_HOME` is read from where the agent starts, the worktree, so the repository would
/// supply Codex's own folder. An empty one is taken as unset.
fn safe_home(home: &Path, worktree: &Path) -> bool {
    home.as_os_str().is_empty() || (home.is_absolute() && !within(home, worktree))
}

impl Adapter for CodexAdapter {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            usage: true,
            live_usage: false,
            estimated_cost: false,
            dollar_limit: false,
            turn_limit: false,
            tool_allowlist: false,
            sandbox: cfg!(not(windows)),
        }
    }

    fn containment(&self) -> Containment {
        Containment {
            sandbox: self.capabilities().sandbox,
            gaps: vec![
                "its flags and sandbox settings are not confirmed against a real Codex",
                "it can run any command, the repository's code included",
                "its sandbox does not hide the owner's files, logins or keychain from it",
                "its token and dollar limits are checked only when a turn ends",
            ],
        }
    }

    fn run(
        &self,
        job: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, Error> {
        let prompt = prompt(job, COMMIT_LINE)?;
        let mut command = self.command(job)?;
        if let Some(warning) = self.containment().warning() {
            if !job.accept_not_contained {
                return Err(Error::NotContained(warning));
            }
        }
        isolate(job).map_err(|e| Error::Spawn(format!("the job's settings folder: {e}")))?;
        if stop.is_stopped() {
            return Err(Error::Invalid("it was stopped before it started"));
        }
        let mut roots = vec![job.worktree.clone()];
        roots.extend(fs::canonicalize(&job.worktree));
        let started = Instant::now();
        let mut running = common::spawn(&mut command)?;
        let mut parser = Parser::new(roots, job.model.as_deref());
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
        let result = parser.success.map(|ok| (ok, false));
        let initialised = parser.session_id.is_some();
        Ok(Report {
            outcome: common::outcome(&watched, &parser, self.bounds, initialised, result),
            session_id: parser.session_id.clone(),
            usage: parser.usage,
            estimated_usd: None,
            duration: started.elapsed(),
            turns: parser.turns,
            steps: parser.steps,
            unread_lines: parser.bad_lines + watched.long_lines,
        })
    }
}

/// Reads the `--json` lines, keeping only ids, numbers, kinds of tool and file paths.
#[derive(Default)]
struct Parser {
    roots: Vec<PathBuf>,
    model: String,
    session_id: Option<String>,
    /// Set by the end of a turn.
    success: Option<bool>,
    unsafe_start: bool,
    bad_lines: u64,
    steps: u64,
    /// Messages, commands and file changes. Codex reports no count of model messages, and this is
    /// at least as high, so a turn limit is reached no later than it should be.
    turns: u64,
    usage: Tokens,
    /// Items already counted: one is announced when it starts and again when it ends.
    seen: HashSet<String>,
}

impl Parser {
    fn new(roots: Vec<PathBuf>, model: Option<&str>) -> Parser {
        Parser {
            roots,
            model: clean(model.unwrap_or_default(), 100),
            ..Default::default()
        }
    }

    fn item(&mut self, item: &Value, out: &mut Vec<AgentEvent>) {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
        let tool = match kind {
            "agent_message" => None,
            "command_execution" => Some("command"),
            "file_change" => Some("edit"),
            // Both were turned off.
            "mcp_tool_call" | "web_search" => {
                self.unsafe_start = true;
                return;
            }
            // Reasoning, plans and notices.
            _ => return,
        };
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            self.bad_lines += 1;
            return;
        };
        let id: String = id.chars().take(128).collect();
        if self.seen.len() >= MAX_ITEMS || !self.seen.insert(id) {
            return;
        }
        // Work before the session was announced is not the stream that was asked for.
        if self.session_id.is_none() {
            self.unsafe_start = true;
        }
        self.turns += 1;
        out.push(AgentEvent::Turn(self.turns));
        let Some(tool) = tool else { return };
        let changes = item.get("changes").and_then(Value::as_array);
        let paths: Vec<Option<String>> = match changes {
            Some(c) if tool == "edit" && !c.is_empty() => c
                .iter()
                .map(|c| {
                    let path = c.get("path").and_then(Value::as_str);
                    path.map(|p| shown_path(&self.roots, p))
                })
                .collect(),
            _ => vec![None],
        };
        for path in paths {
            self.steps += 1;
            if self.steps <= MAX_STEPS_SENT {
                out.push(AgentEvent::Step {
                    tool: tool.to_string(),
                    path,
                });
            }
        }
    }

    /// `input_tokens` is taken to include the cached ones, as in OpenAI's API, and `output_tokens`
    /// the reasoning ones.
    fn completed(&mut self, v: &Value, out: &mut Vec<AgentEvent>) {
        self.success = Some(true);
        let Some(u) = v.get("usage") else { return };
        let input = number(u, "input_tokens");
        let cached = number(u, "cached_input_tokens");
        let t = &mut self.usage;
        // More cached than input would mean they are counted apart: then nothing is taken off.
        t.input = t
            .input
            .saturating_add(input.checked_sub(cached).unwrap_or(input));
        t.output = t.output.saturating_add(number(u, "output_tokens"));
        t.cache_read = t.cache_read.saturating_add(cached);
        out.push(AgentEvent::Usage(self.usage));
    }
}

impl Lines for Parser {
    fn line(&mut self, line: &[u8], out: &mut Vec<AgentEvent>) {
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        let Ok(v @ Value::Object(_)) = serde_json::from_slice::<Value>(line) else {
            self.bad_lines += 1;
            return;
        };
        match v.get("type").and_then(Value::as_str) {
            Some("thread.started") => {
                let id = v
                    .get("thread_id")
                    .and_then(Value::as_str)
                    .and_then(plain_id);
                if let (None, Some(id)) = (&self.session_id, id) {
                    self.session_id = Some(id.clone());
                    out.push(AgentEvent::Started {
                        session_id: id,
                        model: self.model.clone(),
                    });
                }
            }
            Some("item.started" | "item.updated" | "item.completed") => match v.get("item") {
                Some(item) => self.item(item, out),
                None => self.bad_lines += 1,
            },
            Some("turn.completed") => self.completed(&v, out),
            Some("turn.failed") => self.success = Some(false),
            // `error` can be a retry that goes on, so the turn's end and the exit status decide.
            Some(_) => {}
            None => self.bad_lines += 1,
        }
    }
    fn unsafe_start(&self) -> bool {
        self.unsafe_start
    }
    fn bad_lines(&self) -> u64 {
        self.bad_lines
    }
    fn finished(&self) -> bool {
        self.success.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(p: &mut Parser, lines: &[&str]) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        for l in lines {
            p.line(l.as_bytes(), &mut out);
        }
        out
    }

    #[test]
    fn steps_carry_kinds_and_file_paths_and_never_contents() {
        let root = std::env::temp_dir().join("wt");
        let file = serde_json::to_string(&root.join("a.rs").to_string_lossy()).unwrap();
        let change = format!(
            r#"{{"type":"item.completed","item":{{"id":"i2","type":"file_change","changes":[{{"path":{file},"diff":"SECRET"}}]}}}}"#
        );
        let mut p = Parser::new(vec![root], Some("m"));
        let got = feed(
            &mut p,
            &[
                r#"{"type":"thread.started","thread_id":"t-1"}"#,
                r#"{"type":"item.started","item":{"id":"i1","type":"command_execution","command":"echo SECRET"}}"#,
                r#"{"type":"item.completed","item":{"id":"i1","type":"command_execution","aggregated_output":"SECRET"}}"#,
                &change,
                r#"{"type":"item.completed","item":{"id":"i3","type":"reasoning","text":"SECRET"}}"#,
                r#"{"type":"item.completed","item":{"id":"i4","type":"agent_message","text":"SECRET"}}"#,
                r#"{"type":"error","message":"SECRET"}"#,
            ],
        );
        assert!(!format!("{got:?}").contains("SECRET"));
        assert_eq!((p.turns, p.steps), (3, 2));
        assert!(got.contains(&AgentEvent::Step {
            tool: "edit".into(),
            path: Some("a.rs".into())
        }));
        assert_eq!(p.success, None, "a passing error does not end the turn");
        assert!(!p.unsafe_start);
    }

    #[test]
    fn cached_input_is_a_cache_read_and_not_billable() {
        let mut p = Parser::default();
        feed(
            &mut p,
            &[
                r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":60,"output_tokens":7,"reasoning_output_tokens":5}}"#,
            ],
        );
        assert_eq!(
            (p.usage.input, p.usage.cache_read, p.usage.output),
            (40, 60, 7)
        );
        assert_eq!(p.usage.billable(), 47);
        let mut p = Parser::default();
        feed(
            &mut p,
            &[r#"{"type":"turn.completed","usage":{"input_tokens":1,"cached_input_tokens":60}}"#],
        );
        assert_eq!(p.usage.input, 1);
    }

    #[test]
    fn junk_wide_access_and_early_work_are_noticed() {
        let mut p = Parser::default();
        feed(&mut p, &["no", "[1]", r#"{"x":1}"#]);
        assert_eq!(p.bad_lines, 3);
        for line in [
            r#"{"type":"item.started","item":{"id":"a","type":"mcp_tool_call"}}"#,
            r#"{"type":"item.started","item":{"id":"a","type":"web_search"}}"#,
            r#"{"type":"item.started","item":{"id":"a","type":"command_execution"}}"#,
        ] {
            let mut p = Parser::default();
            feed(&mut p, &[line]);
            assert!(p.unsafe_start, "{line}");
        }
    }

    #[test]
    fn codex_home_must_be_absolute_and_outside_the_worktree() {
        let d = tempfile::tempdir().unwrap();
        let wt = d.path().join("wt");
        fs::create_dir(&wt).unwrap();
        assert!(safe_home(Path::new(""), &wt));
        assert!(safe_home(&d.path().join("codex-home"), &wt));
        for bad in [PathBuf::from(".codex-home"), wt.clone(), wt.join("h")] {
            assert!(!safe_home(&bad, &wt), "{bad:?}");
        }
    }

    #[test]
    fn a_job_the_adapter_cannot_honour_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let program = d.path().join("codex.exe");
        fs::write(&program, "").unwrap();
        let worktree = d.path().join("wt");
        fs::create_dir_all(worktree.join(".git")).unwrap();
        let job = JobSpec {
            worktree,
            scratch: d.path().join("scratch"),
            item_id: "C8".into(),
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
                wall: std::time::Duration::from_secs(1),
                idle: None,
                grace: std::time::Duration::from_secs(1),
            },
            max_usd: None,
            accept_not_contained: true,
        };
        let adapter = CodexAdapter::new(program);
        assert_eq!(adapter.command(&job).is_ok(), cfg!(not(windows)));
        let mut hidden = job.clone();
        hidden.deny_read = vec![d.path().join("data")];
        assert!(adapter.command(&hidden).is_err());
        let mut capped = job.clone();
        capped.max_usd = Some(1.0);
        assert!(adapter.command(&capped).is_err());
    }
}
