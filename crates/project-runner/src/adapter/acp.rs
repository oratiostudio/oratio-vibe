//! A generic adapter for command-line agents that speak the Agent Client Protocol (ACP): JSON-RPC 2.0,
//! one message a line, over standard input and output.
//!
//! **Nothing here was checked against a real ACP agent.** The method names, fields, tool kinds, stop
//! reasons and token fields are from memory of the protocol's documentation (version 1), and the tests
//! use a fake program.
//!
//! The protocol cannot hold an agent to file tools. An ACP agent runs its own tools and asks permission
//! only when it chooses to, and the kind it gives a tool is its own word. The adapter therefore declares
//! no tool allowlist, and [`crate::merge_loop`] refuses it: `AGENTS.md` lets the runner's agent edit files
//! and run a short list of commands, which this cannot promise. What the adapter does on top:
//!
//! - it offers no file or terminal methods, so the runner reads and writes no file for the agent, and a
//!   request for one ends the turn;
//! - it asks for no MCP servers;
//! - it allows one call at a time of a file tool whose paths are all in the worktree and outside `.git`
//!   (and, for a change, are not the worktree itself), and rejects every other permission request;
//! - it ends a turn whose agent reports running a tool that is not a file tool or a call that was
//!   rejected, or changing a file that is not such a path. A call reported as failed without having
//!   been rejected counts as run. All of that is noticed after the fact and prevents nothing. Only the
//!   paths in a call's locations and diffs are seen, not those in its raw input.
//!
//! It takes no model, dollar or turn setting. Tokens are read from the answer to the prompt, if the agent
//! gives them there; a turn without them is of unknown cost (see [`crate::supervise`]).
//!
//! The command goes to the program directly, never through a shell. The prompt goes to standard input and
//! the environment is built from a short list, so no token or key of the runner's reaches the agent.

pub use super::common::Bounds;
use super::common::{self, isolate, prompt, within, Lines};
use super::stream::{number, plain_id, shown_path};
use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const PROTOCOL: u64 = 1;
const MAX_ARGS: usize = 64;
const MAX_ARG: usize = 4096;
const MAX_CALLS: usize = 100_000;
const MAX_REQUESTS: u64 = 10_000;
const MAX_STEPS_SENT: u64 = 10_000;
/// The ids of this side's three requests, in the order they are sent.
const INITIALIZE: u64 = 1;
const NEW_SESSION: u64 = 2;
const PROMPT: u64 = 3;
const COMMIT_LINE: &str = "You are given no shell: leave your changes in the files. Do not run commands, commit, push, open a pull request or merge: the runner commits.";
/// Variables passed on. None of them holds a secret.
const PASSED: [&str; 25] = [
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
pub struct AcpAdapter {
    program: PathBuf,
    args: Vec<String>,
    pub bounds: Bounds,
}

impl AcpAdapter {
    /// `program` is the full path of the agent's executable; `args` puts it in ACP mode.
    pub fn new(program: PathBuf, args: Vec<String>) -> AcpAdapter {
        AcpAdapter {
            program,
            args,
            bounds: Bounds::default(),
        }
    }

    fn command(&self, job: &JobSpec) -> Result<Command, Error> {
        let bad = Error::Invalid;
        common::check_job(&self.program, job)?;
        if job.shell || !job.allow_commands.is_empty() {
            return Err(bad("an ACP agent is given no shell and no commands"));
        }
        if !job.deny_read.is_empty() {
            return Err(bad(
                "an ACP agent cannot be kept from reading the denied folders",
            ));
        }
        if job.max_usd.is_some() {
            return Err(bad("an ACP agent takes no dollar limit"));
        }
        if job.model.is_some() {
            return Err(bad("an ACP agent takes no model setting"));
        }
        if within(&self.program, &job.worktree) {
            return Err(bad("the agent program is inside the worktree"));
        }
        if self.args.len() > MAX_ARGS
            || self
                .args
                .iter()
                .any(|a| a.len() > MAX_ARG || a.chars().any(char::is_control))
        {
            return Err(bad("the agent's arguments are too many, long or not text"));
        }
        // The agent starts in the worktree: an argument must not pick up a file of the repository's.
        if self
            .args
            .iter()
            .filter(|a| !a.is_empty() && !a.starts_with('-'))
            .any(|a| {
                let path = job.worktree.join(a);
                path.symlink_metadata().is_ok() && within(&path, &job.worktree)
            })
        {
            return Err(bad("an argument names a file in the worktree"));
        }
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .current_dir(&job.worktree)
            .env_clear()
            .envs(common::environment(job, &PASSED))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(command)
    }
}

impl Adapter for AcpAdapter {
    fn name(&self) -> &'static str {
        "acp"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            // Only if the agent gives them; a turn without is of unknown cost, not free.
            usage: true,
            live_usage: false,
            estimated_cost: false,
            dollar_limit: false,
            turn_limit: false,
            tool_allowlist: false,
            sandbox: false,
        }
    }

    fn containment(&self) -> Containment {
        Containment {
            sandbox: false,
            gaps: vec![
                "it has not been run against a real ACP agent",
                "it has no sandbox and no tool allowlist: the agent can run any command and reach the network",
                "what its tools do is known only from what the agent says",
                "the owner's files, logins, keychain and the agent's own settings are open to it",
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
        let cwd = fs::canonicalize(&job.worktree)
            .map_err(|e| Error::Spawn(format!("the worktree: {e}")))?;
        let mut roots = vec![job.worktree.clone()];
        roots.push(cwd);
        let started = Instant::now();
        let mut running = common::spawn(&mut command)?;
        let mut parser = Parser::new(roots, job.worktree.clone(), prompt);
        let hello = message(json!({
            "id": INITIALIZE,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                },
            },
        }));
        let watched = common::watch(
            &mut running,
            hello,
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
            turns: parser.turns(),
            steps: parser.steps,
            unread_lines: parser.bad_lines + watched.long_lines,
        })
    }
}

/// One JSON-RPC message as a line. JSON escapes every newline inside it.
fn message(mut body: Value) -> String {
    body["jsonrpc"] = "2.0".into();
    format!("{body}\n")
}

/// The protocol's tool kinds. An unknown one is `other`.
fn kind_of(v: &Value) -> Option<&'static str> {
    const KINDS: [&str; 10] = [
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "switch_mode",
        "other",
    ];
    let kind = v.get("kind")?.as_str()?;
    Some(KINDS.into_iter().find(|k| *k == kind).unwrap_or("other"))
}

fn changes(kind: &str) -> bool {
    matches!(kind, "edit" | "delete" | "move")
}

/// A tool that only reads or changes files, or only thinks.
fn file_tool(kind: &str) -> bool {
    changes(kind) || matches!(kind, "read" | "search" | "think")
}

/// The paths a message names, in its locations and its diffs, and whether one of them is unreadable.
fn paths(call: &Value) -> (Vec<&str>, bool) {
    let list = |key| {
        call.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let diffs = list("content").filter(|c| c.get("type").and_then(Value::as_str) == Some("diff"));
    let (mut named, mut unreadable) = (Vec::new(), false);
    for entry in list("locations").chain(diffs) {
        match entry.get("path").and_then(Value::as_str) {
            Some(path) => named.push(path),
            None => unreadable = true,
        }
    }
    (named, unreadable)
}

fn call_id(v: &Value) -> Option<&str> {
    let id = v.get("toolCallId").and_then(Value::as_str);
    id.filter(|i| !i.is_empty() && i.len() <= 256)
}

#[derive(Debug, Clone)]
struct Call {
    kind: &'static str,
    /// Every path named so far is one the agent may work on.
    inside: bool,
    named: bool,
    /// A path named so far is the worktree itself, which holds `.git`.
    whole: bool,
    rejected: bool,
    /// An update has said it ran.
    ran: bool,
}

impl Call {
    /// A file tool, with no path that it may not work on.
    fn harmless(&self) -> bool {
        file_tool(self.kind) && (!changes(self.kind) || (self.inside && !self.whole))
    }
}

/// The conversation: reads the agent's messages, keeping only ids, numbers, tool kinds and file paths,
/// and queues the answers.
#[derive(Default)]
struct Parser {
    roots: Vec<PathBuf>,
    worktree: PathBuf,
    /// Sent once the session exists.
    prompt: Option<String>,
    /// `initialize` was answered and `session/new` sent.
    greeted: bool,
    prompted: bool,
    out: Vec<String>,
    session_id: Option<String>,
    success: Option<bool>,
    unsafe_start: bool,
    bad_lines: u64,
    requests: u64,
    steps: u64,
    /// Tool calls and stretches of message text. ACP reports no count of model messages.
    counted: u64,
    in_message: bool,
    usage: Tokens,
    calls: HashMap<String, Call>,
}

impl Parser {
    fn new(roots: Vec<PathBuf>, worktree: PathBuf, prompt: String) -> Parser {
        Parser {
            roots,
            worktree,
            prompt: Some(prompt),
            ..Default::default()
        }
    }

    /// A prompt that was sent counts as a turn, whatever came back: the model may have run.
    fn turns(&self) -> u64 {
        self.counted.max(u64::from(self.prompted))
    }

    fn count(&mut self, out: &mut Vec<AgentEvent>) {
        let before = self.turns();
        self.counted += 1;
        if self.turns() > before {
            out.push(AgentEvent::Turn(self.turns()));
        }
    }

    /// Whether the agent may work on this path: in the worktree, not in `.git` and through no link.
    fn may_touch(&self, path: &str) -> bool {
        let path = Path::new(path);
        let Some((root, rest)) = self
            .roots
            .iter()
            .find_map(|r| Some((r, path.strip_prefix(r).ok()?)))
        else {
            return false;
        };
        let mut at = root.clone();
        for part in rest.components() {
            let Component::Normal(name) = part else {
                return false;
            };
            // On Windows a colon names a stream: `.git::$INDEX_ALLOCATION` is `.git`.
            if cfg!(windows) && name.to_string_lossy().contains(':') {
                return false;
            }
            // Windows drops trailing dots and spaces from a name.
            let plain = name.to_string_lossy();
            let plain = plain.trim_end_matches(['.', ' ']);
            if plain.eq_ignore_ascii_case(".git") || plain.eq_ignore_ascii_case("git~1") {
                return false;
            }
            at.push(name);
            if at.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
                return false;
            }
        }
        within(&at, &self.worktree)
    }

    /// Takes in what one message says about a tool call, and returns the call as known now.
    fn call(&mut self, v: &Value, out: &mut Vec<AgentEvent>) -> Option<Call> {
        let Some(id) = call_id(v) else {
            self.bad_lines += 1;
            return None;
        };
        let (named, unreadable) = paths(v);
        let inside = !unreadable && named.iter().all(|p| self.may_touch(p));
        let whole = named.iter().any(|p| {
            let path = Path::new(p);
            self.roots.iter().any(|r| path == r)
        });
        let new = !self.calls.contains_key(id);
        if new && self.calls.len() >= MAX_CALLS {
            self.unsafe_start = true;
            return None;
        }
        let call = self.calls.entry(id.to_string()).or_insert(Call {
            kind: "other",
            inside: true,
            named: false,
            whole: false,
            rejected: false,
            ran: false,
        });
        if let Some(kind) = kind_of(v) {
            // A call cannot be made to look harmless after the fact.
            if file_tool(call.kind) || new {
                call.kind = kind;
            }
        }
        call.inside &= inside;
        call.named |= !named.is_empty();
        call.whole |= whole;
        let call = call.clone();
        if new {
            self.in_message = false;
            self.count(out);
            self.steps += 1;
            if self.steps <= MAX_STEPS_SENT {
                out.push(AgentEvent::Step {
                    tool: call.kind.to_string(),
                    path: named.first().map(|p| shown_path(&self.roots, p)),
                });
            }
        }
        Some(call)
    }

    fn update(&mut self, v: &Value, out: &mut Vec<AgentEvent>) {
        let Some(update) = v.get("update") else {
            self.bad_lines += 1;
            return;
        };
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk" | "agent_thought_chunk") => {
                if !std::mem::replace(&mut self.in_message, true) {
                    self.count(out);
                }
            }
            Some("tool_call" | "tool_call_update") => {
                // Work before the prompt was sent is not the conversation that was asked for.
                if !self.prompted || v.get("sessionId").and_then(Value::as_str) != self.session() {
                    self.unsafe_start = true;
                }
                if self.call(update, out).is_none() {
                    return;
                }
                self.judge(update, update.get("status").and_then(Value::as_str));
            }
            // Plans, modes, commands on offer and the size of the context.
            Some(_) => {}
            None => self.bad_lines += 1,
        }
    }

    /// Ends the turn if a call that has run was not one the agent may make. A later update can name
    /// another path or kind for a call that ran, so what it said before is kept.
    fn judge(&mut self, v: &Value, status: Option<&str>) {
        let Some(call) = call_id(v).and_then(|id| self.calls.get_mut(id)) else {
            return;
        };
        let started = matches!(status, Some("in_progress" | "completed"));
        // A rejected call ends as failed. One never rejected that failed may have run.
        call.ran |= started || (status == Some("failed") && !call.rejected);
        if (started && call.rejected) || (call.ran && !call.harmless()) {
            self.unsafe_start = true;
        }
    }

    fn session(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// A request of the agent's, which must be answered.
    fn request(&mut self, id: &Value, method: &str, v: &Value, out: &mut Vec<AgentEvent>) {
        self.requests += 1;
        let plain = id.is_u64() || id.is_i64() || id.as_str().is_some_and(|s| s.len() <= 128);
        if !plain || self.requests > MAX_REQUESTS {
            self.unsafe_start = true;
            return;
        }
        if method == "session/request_permission" {
            let params = v.get("params").unwrap_or(&Value::Null);
            let tool = params.get("toolCall").unwrap_or(&Value::Null);
            let allowed = self.prompted
                && params.get("sessionId").and_then(Value::as_str) == self.session()
                && tool.is_object()
                && self.call(tool, out).is_some_and(|c| {
                    file_tool(c.kind) && c.named && c.inside && !(changes(c.kind) && c.whole)
                });
            self.judge(tool, None);
            if !allowed {
                if let Some(call) = call_id(tool).and_then(|id| self.calls.get_mut(id)) {
                    call.rejected = true;
                }
            }
            // Never `allow_always`, which would stop the agent asking.
            let wanted = if allowed { "allow_once" } else { "reject_once" };
            let options = params.get("options").and_then(Value::as_array);
            let chosen = options.into_iter().flatten().find_map(|o| {
                let id = o.get("optionId").and_then(Value::as_str)?;
                (o.get("kind").and_then(Value::as_str) == Some(wanted) && id.len() <= 128)
                    .then(|| id.to_string())
            });
            let outcome = match chosen {
                Some(option) => json!({ "outcome": "selected", "optionId": option }),
                None => json!({ "outcome": "cancelled" }),
            };
            self.out.push(message(
                json!({ "id": id, "result": { "outcome": outcome } }),
            ));
        } else if method.starts_with("fs/") || method.starts_with("terminal/") {
            // Neither was offered.
            self.unsafe_start = true;
        } else {
            self.out.push(message(
                json!({ "id": id, "error": { "code": -32601, "message": "not supported" } }),
            ));
        }
    }

    /// The answer to one of this side's requests.
    fn answer(&mut self, id: u64, v: &Value, out: &mut Vec<AgentEvent>) {
        let expected = if self.prompted {
            PROMPT
        } else if self.greeted {
            NEW_SESSION
        } else {
            INITIALIZE
        };
        if id != expected || self.success.is_some() {
            self.bad_lines += 1;
            return;
        }
        // An error, a refused login among them, ends the turn.
        let Some(result) = v.get("result").filter(|r| r.is_object()) else {
            self.success = Some(false);
            return;
        };
        match id {
            INITIALIZE => {
                if result.get("protocolVersion").and_then(Value::as_u64) != Some(PROTOCOL) {
                    self.success = Some(false);
                    return;
                }
                self.greeted = true;
                // On Windows the resolved spelling is a `\\?\` path, which an agent may not read.
                let cwd = if cfg!(windows) {
                    self.roots.first()
                } else {
                    self.roots.last()
                };
                let cwd = cwd.cloned().unwrap_or_default();
                self.out.push(message(json!({
                    "id": NEW_SESSION,
                    "method": "session/new",
                    "params": { "cwd": cwd.to_string_lossy(), "mcpServers": [] },
                })));
            }
            NEW_SESSION => {
                let session = result.get("sessionId").and_then(Value::as_str);
                let (Some(session), Some(prompt)) =
                    (session.and_then(plain_id), self.prompt.take())
                else {
                    self.success = Some(false);
                    return;
                };
                self.session_id = Some(session.clone());
                self.prompted = true;
                out.push(AgentEvent::Started {
                    session_id: session.clone(),
                    model: String::new(),
                });
                out.push(AgentEvent::Turn(self.turns()));
                self.out.push(message(json!({
                    "id": PROMPT,
                    "method": "session/prompt",
                    "params": {
                        "sessionId": session,
                        "prompt": [{ "type": "text", "text": prompt }],
                    },
                })));
            }
            _ => {
                let reason = result.get("stopReason").and_then(Value::as_str);
                self.success = Some(reason == Some("end_turn"));
                if let Some(usage) = result.get("usage").and_then(tokens) {
                    self.usage = usage;
                    out.push(AgentEvent::Usage(usage));
                }
            }
        }
    }
}

/// Both main counts, or nothing: half a figure would pass for a low one. The fields are not part of the
/// protocol's first version. Whether the input count includes cached tokens is not known, so nothing is
/// taken off it: at worst a job reaches its limit early.
fn tokens(u: &Value) -> Option<Tokens> {
    u.get("inputTokens")?.as_u64()?;
    u.get("outputTokens")?.as_u64()?;
    Some(Tokens {
        input: number(u, "inputTokens"),
        output: number(u, "outputTokens").saturating_add(number(u, "thoughtTokens")),
        cache_creation: number(u, "cachedWriteTokens"),
        cache_read: number(u, "cachedReadTokens"),
    })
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
        let method = v.get("method").and_then(Value::as_str);
        match (method, v.get("id")) {
            (Some(method), Some(id)) => self.request(id, method, &v, out),
            (Some("session/update"), None) => {
                self.update(v.get("params").unwrap_or(&Value::Null), out)
            }
            // Other notifications.
            (Some(_), None) => {}
            (None, Some(id)) => match id.as_u64() {
                Some(id) => self.answer(id, &v, out),
                None => self.bad_lines += 1,
            },
            (None, None) => self.bad_lines += 1,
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
    fn converses(&self) -> bool {
        true
    }
    fn outgoing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.out)
    }
}
