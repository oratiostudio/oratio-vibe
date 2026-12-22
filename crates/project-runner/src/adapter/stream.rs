//! Reads Claude Code's `--output-format stream-json` lines, keeping only ids, numbers, tool names and
//! file paths. Event shapes are those documented for the Agent SDK's `SDKMessage`.

use super::{AgentEvent, Tokens};
use crate::store::is_unsafe_to_show;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

const MAX_STEPS_SENT: u64 = 10_000;
const MAX_MESSAGES: usize = 100_000;
const FILE_TOOLS: [&str; 7] = [
    "Read",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "Glob",
    "Grep",
];

/// The final `result` message.
#[derive(Debug, Clone, PartialEq)]
pub struct Final {
    pub success: bool,
    pub limit_hit: bool,
    pub turns: u64,
    pub usd: Option<f64>,
}

#[derive(Default)]
pub struct Parser {
    /// Spellings of the worktree, so paths inside it are shown relative.
    roots: Vec<PathBuf>,
    pub session_id: Option<String>,
    pub result: Option<Final>,
    pub initialised: bool,
    /// The agent reported more access than was asked for.
    pub unsafe_start: bool,
    pub bad_lines: u64,
    pub steps: u64,
    messages: HashMap<String, Tokens>,
    running: Tokens,
    final_usage: Tokens,
}

pub(super) fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|&c| !is_unsafe_to_show(c))
        .take(max)
        .collect()
}

/// The path relative to the worktree when it is inside it.
pub(super) fn shown_path(roots: &[PathBuf], p: &str) -> String {
    let path = std::path::Path::new(p);
    let relative = roots
        .iter()
        .find_map(|r| path.strip_prefix(r).ok())
        .and_then(|r| r.to_str());
    clean(relative.unwrap_or(p), 300)
}

/// A session id is only ever letters, digits, `-` and `_`.
fn session_id(v: &Value) -> Option<String> {
    plain_id(v.get("session_id")?.as_str()?)
}

pub(super) fn plain_id(s: &str) -> Option<String> {
    (!s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| s.to_string())
}

pub(super) fn number(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// The API's usage object.
fn api_usage(u: &Value) -> Tokens {
    Tokens {
        input: number(u, "input_tokens"),
        output: number(u, "output_tokens"),
        cache_creation: number(u, "cache_creation_input_tokens"),
        cache_read: number(u, "cache_read_input_tokens"),
    }
}

fn max(a: Tokens, b: Tokens) -> Tokens {
    Tokens {
        input: a.input.max(b.input),
        output: a.output.max(b.output),
        cache_creation: a.cache_creation.max(b.cache_creation),
        cache_read: a.cache_read.max(b.cache_read),
    }
}

impl Parser {
    pub fn new(roots: Vec<PathBuf>) -> Parser {
        Parser {
            roots,
            ..Default::default()
        }
    }

    /// The final totals where they are higher, else what was added up from the messages.
    pub fn usage(&self) -> Tokens {
        max(self.running, self.final_usage)
    }

    pub fn turns(&self) -> u64 {
        match &self.result {
            Some(r) => r.turns,
            None => self.messages.len() as u64,
        }
    }

    pub fn line(&mut self, line: &[u8], out: &mut Vec<AgentEvent>) {
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        let Ok(v @ Value::Object(_)) = serde_json::from_slice::<Value>(line) else {
            self.bad_lines += 1;
            return;
        };
        match v.get("type").and_then(Value::as_str) {
            Some("system") if v.get("subtype").and_then(Value::as_str) == Some("init") => {
                self.init(&v, out)
            }
            Some("assistant") => self.assistant(&v, out),
            Some("result") => self.finish(&v),
            // Tool results, partial messages and notices carry contents: nothing is read from them.
            Some(_) => {}
            None => self.bad_lines += 1,
        }
    }

    fn init(&mut self, v: &Value, out: &mut Vec<AgentEvent>) {
        self.initialised = true;
        let mode = v.get("permissionMode").and_then(Value::as_str);
        let servers = v.get("mcp_servers").and_then(Value::as_array);
        // A list that is missing or is not a list proves nothing.
        if mode != Some("dontAsk") || !servers.is_some_and(Vec::is_empty) {
            self.unsafe_start = true;
        }
        if let Some(id) = session_id(v) {
            self.session_id = Some(id.clone());
            let model = v.get("model").and_then(Value::as_str).unwrap_or_default();
            out.push(AgentEvent::Started {
                session_id: id,
                model: clean(model, 100),
            });
        }
    }

    fn assistant(&mut self, v: &Value, out: &mut Vec<AgentEvent>) {
        let Some(m) = v.get("message") else {
            self.bad_lines += 1;
            return;
        };
        // One API message can arrive as several lines with the same id: count it once.
        if let (Some(id), Some(u)) = (m.get("id").and_then(Value::as_str), m.get("usage")) {
            let id: String = id.chars().take(128).collect();
            let before = self.messages.get(&id).copied();
            if before.is_some() || self.messages.len() < MAX_MESSAGES {
                let old = before.unwrap_or_default();
                let new = max(old, api_usage(u));
                self.messages.insert(id, new);
                if before.is_none() {
                    out.push(AgentEvent::Turn(self.messages.len() as u64));
                }
                if new != old {
                    let r = &mut self.running;
                    r.input = r.input.saturating_add(new.input - old.input);
                    r.output = r.output.saturating_add(new.output - old.output);
                    r.cache_creation = r
                        .cache_creation
                        .saturating_add(new.cache_creation - old.cache_creation);
                    r.cache_read = r.cache_read.saturating_add(new.cache_read - old.cache_read);
                    out.push(AgentEvent::Usage(self.running));
                }
            }
        }
        let blocks = m.get("content").and_then(Value::as_array);
        for b in blocks.into_iter().flatten() {
            if b.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            // A tool used before the start was checked ran unchecked.
            if !self.initialised {
                self.unsafe_start = true;
            }
            self.steps += 1;
            if self.steps > MAX_STEPS_SENT {
                continue;
            }
            let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
            let plain = !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.:".contains(&c));
            let tool = if plain { name } else { "unknown" };
            let path = FILE_TOOLS.contains(&tool).then(|| {
                let input = b.get("input")?;
                ["file_path", "notebook_path", "path"]
                    .iter()
                    .find_map(|k| input.get(k)?.as_str())
                    .map(|p| self.shown_path(p))
            });
            out.push(AgentEvent::Step {
                tool: tool.to_string(),
                path: path.flatten(),
            });
        }
    }

    fn shown_path(&self, p: &str) -> String {
        shown_path(&self.roots, p)
    }

    fn finish(&mut self, v: &Value) {
        let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or_default();
        let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(true);
        if let Some(id) = session_id(v) {
            self.session_id = Some(id);
        }
        // `modelUsage` covers every model call; `usage` only the main loop.
        let mut total = Tokens::default();
        let models = v.get("modelUsage").and_then(Value::as_object);
        for u in models.into_iter().flat_map(|m| m.values()) {
            total.input = total.input.saturating_add(number(u, "inputTokens"));
            total.output = total.output.saturating_add(number(u, "outputTokens"));
            total.cache_creation = total
                .cache_creation
                .saturating_add(number(u, "cacheCreationInputTokens"));
            total.cache_read = total
                .cache_read
                .saturating_add(number(u, "cacheReadInputTokens"));
        }
        if let Some(u) = v.get("usage") {
            total = max(total, api_usage(u));
        }
        self.final_usage = total;
        self.result = Some(Final {
            success: subtype == "success" && !is_error,
            limit_hit: matches!(subtype, "error_max_budget_usd" | "error_max_turns"),
            turns: number(v, "num_turns"),
            usd: v
                .get("total_cost_usd")
                .and_then(Value::as_f64)
                .filter(|u| u.is_finite() && *u >= 0.0),
        });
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
    fn steps_carry_names_and_file_paths_and_never_contents() {
        let root = std::env::temp_dir().join("wt");
        let file = serde_json::to_string(&root.join("a.rs").to_string_lossy()).unwrap();
        let line = format!(
            r#"{{"type":"assistant","message":{{"id":"m","content":[
            {{"type":"text","text":"SECRET"}},
            {{"type":"tool_use","name":"Write","input":{{"file_path":{file},"content":"SECRET"}}}},
            {{"type":"tool_use","name":"Bash","input":{{"command":"echo SECRET","path":"SECRET"}}}},
            {{"type":"tool_use","name":"Grep","input":{{"pattern":"SECRET"}}}},
            {{"type":"tool_use","name":"a b\u001b","input":{{}}}}]}}}}"#
        );
        let mut p = Parser::new(vec![root]);
        let got = feed(&mut p, &[&line]);
        let step = |tool: &str, path: Option<&str>| AgentEvent::Step {
            tool: tool.into(),
            path: path.map(Into::into),
        };
        assert_eq!(
            got,
            vec![
                step("Write", Some("a.rs")),
                step("Bash", None),
                step("Grep", None),
                step("unknown", None),
            ]
        );
        assert!(!format!("{got:?}").contains("SECRET"));
        assert_eq!(p.steps, 4);
    }

    #[test]
    fn a_message_split_over_lines_is_counted_once_and_the_result_wins() {
        let a = r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":10,"output_tokens":1,"cache_creation_input_tokens":100,"cache_read_input_tokens":null},"content":[]}}"#;
        let b = r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":10,"output_tokens":5},"content":[]}}"#;
        let mut p = Parser::new(Vec::new());
        feed(&mut p, &[a, b, a]);
        let t = |input, output, cache_creation, cache_read| Tokens {
            input,
            output,
            cache_creation,
            cache_read,
        };
        assert_eq!(p.usage(), t(10, 5, 100, 0));
        assert_eq!(p.turns(), 1);
        feed(
            &mut p,
            &[
                r#"{"type":"result","subtype":"success","is_error":false,"num_turns":3,"total_cost_usd":0.5,"session_id":"s-1","usage":{"input_tokens":11},"modelUsage":{"x":{"inputTokens":20,"outputTokens":6,"cacheReadInputTokens":7,"cacheCreationInputTokens":100},"y":{"inputTokens":1}}}"#,
            ],
        );
        assert_eq!(p.usage(), t(21, 6, 100, 7));
        assert_eq!(p.turns(), 3);
        assert_eq!(p.result.unwrap().usd, Some(0.5));
    }

    #[test]
    fn a_long_message_id_is_counted_once() {
        let line = format!(
            r#"{{"type":"assistant","message":{{"id":"{}","usage":{{"input_tokens":10}},"content":[]}}}}"#,
            "m".repeat(200)
        );
        let mut p = Parser::new(Vec::new());
        feed(&mut p, &[&line, &line, &line]);
        assert_eq!((p.usage().input, p.turns()), (10, 1));
    }

    #[test]
    fn errors_junk_and_wide_access_are_noticed() {
        let mut p = Parser::new(Vec::new());
        let got = feed(
            &mut p,
            &[
                "not json",
                "[1]",
                r#"{"no":"type"}"#,
                r#"{"type":"assistant"}"#,
                "",
                r#"{"type":"something new"}"#,
                r#"{"type":"user","message":{"content":"SECRET"}}"#,
                r#"{"type":"system","subtype":"init","permissionMode":"bypassPermissions","session_id":"--x y","mcp_servers":[]}"#,
                r#"{"type":"result","subtype":"success","is_error":true}"#,
            ],
        );
        assert!(got.is_empty(), "a bad session id is not passed on");
        assert_eq!(p.bad_lines, 4);
        assert!(p.unsafe_start);
        assert!(!p.result.unwrap().success);
        let mut p = Parser::new(Vec::new());
        feed(
            &mut p,
            &[
                r#"{"type":"system","subtype":"init","permissionMode":"dontAsk","mcp_servers":[{}]}"#,
            ],
        );
        assert!(p.unsafe_start, "an MCP server is more than was asked for");

        for servers in ["", r#","mcp_servers":null"#, r#","mcp_servers":"none""#] {
            let mut p = Parser::new(Vec::new());
            let line = format!(
                r#"{{"type":"system","subtype":"init","permissionMode":"dontAsk"{servers}}}"#
            );
            feed(&mut p, &[&line]);
            assert!(p.unsafe_start, "{line}");
        }
        let mut p = Parser::new(Vec::new());
        feed(
            &mut p,
            &[r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}"#],
        );
        assert!(p.unsafe_start, "a tool ran before the start was checked");
    }
}
