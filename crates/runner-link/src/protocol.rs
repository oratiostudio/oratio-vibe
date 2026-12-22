//! What may be asked and answered. A request is one of a fixed set and is parsed strictly: an unknown
//! type or field, a missing field or a second copy of one makes the whole request invalid.

use serde::{Deserialize, Serialize};

/// The longest request, in bytes.
pub const MAX_REQUEST: usize = 8 * 1024;
/// The longest answer, in bytes.
pub const MAX_REPLY: usize = 256 * 1024;

/// serde also reads a struct or a tagged enum from an array, so `["stop",1]` would be a request. Every
/// message of the link is an object.
pub(crate) fn is_object(json: &[u8]) -> bool {
    json.trim_ascii_start().first() == Some(&b'{')
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    // Braces, so that an extra field is refused here too.
    Status {},
    /// The jobs with what their agents reported, for the app's Live tab. Reads only.
    Live {},
    /// The control messages. Their names and arguments are checked; no runner acts on them yet.
    #[serde(rename_all = "camelCase")]
    Approve {
        repository: String,
        item_id: String,
    },
    Start {
        job: i64,
    },
    Pause {
        repository: String,
    },
    Stop {
        job: i64,
    },
}

impl Request {
    /// The only way the server reads a request.
    pub(crate) fn parse(json: &str) -> Option<Request> {
        if json.len() > MAX_REQUEST || !is_object(json.as_bytes()) {
            return None;
        }
        serde_json::from_str(json).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Reply {
    Status {
        jobs: Vec<JobSummary>,
        /// Jobs that hold a run lock.
        running: u32,
        /// Older jobs were left out.
        truncated: bool,
    },
    Refused {
        reason: Refusal,
    },
    Live {
        jobs: Vec<LiveJob>,
        running: u32,
        /// Older jobs were left out.
        truncated: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// The settings file does not turn the runner on.
    Off,
    /// The request is not one of the fixed set, or an argument is not valid.
    Invalid,
    /// The repository is not in the settings file's list.
    NotEnabled,
    /// This version of the runner cannot do it.
    Unsupported,
    /// The runner could not read its own records.
    Unavailable,
}

/// One job, without any item text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSummary {
    pub id: i64,
    pub repository: String,
    pub item_id: String,
    pub state: String,
    pub pr: Option<u32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveJob {
    pub job: JobSummary,
    pub created_at: i64,
    /// `None` when no agent reported anything for the job.
    pub feed: Option<Feed>,
}

/// Token counts in the four classes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

/// What a job's agent turns reported: numbers, tool names and file paths, never file contents,
/// command output or message text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub started_at: i64,
    pub updated_at: i64,
    pub session_id: Option<String>,
    pub model: Option<String>,
    /// The last turn's result, or `None` while a turn is running (or its runner was killed).
    pub outcome: Option<String>,
    /// All turns together.
    pub tokens: Tokens,
    /// The agent tool's own estimate in millionths of a dollar, over the turns that gave one.
    pub estimated_usd_micros: Option<u64>,
    /// Some finished turn gave no estimate, so the figure is too low.
    pub estimate_incomplete: bool,
    /// What still stands between the agent and the owner's access.
    pub not_contained: Option<String>,
    /// All steps counted; `steps` holds only the latest.
    pub step_count: u64,
    pub steps: Vec<Step>,
}

/// One tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub at: i64,
    pub tool: String,
    pub path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Option<Request> {
        Request::parse(s)
    }

    #[test]
    fn the_fixed_set_is_accepted() {
        assert_eq!(parse(r#"{"type":"status"}"#), Some(Request::Status {}));
        assert_eq!(parse(r#"{"type":"live"}"#), Some(Request::Live {}));
        assert_eq!(
            parse(r#"{"type":"approve","repository":"o/n","itemId":"i1"}"#),
            Some(Request::Approve {
                repository: "o/n".into(),
                item_id: "i1".into()
            })
        );
        for text in [
            r#"{"type":"start","job":1}"#,
            r#"{"type":"pause","repository":"o/n"}"#,
            r#"{"type":"stop","job":1}"#,
        ] {
            assert!(parse(text).is_some(), "{text}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "{}",
            "[]",
            r#""status""#,
            r#"["status"]"#,
            r#"["stop",1]"#,
            r#" ["approve","o/n","i1"]"#,
            r#"{"type":"merge"}"#,
            r#"{"type":"status","extra":1}"#,
            r#"{"type":"live","job":1}"#,
            r#"{"type":"status"}{}"#,
            r#"{"type":"status","type":"status"}"#,
            r#"{"type":"stop"}"#,
            r#"{"type":"stop","job":"1"}"#,
            r#"{"type":"stop","job":1,"job":2}"#,
            r#"{"type":"stop","job":1,"force":true}"#,
            r#"{"type":"start","job":1.5}"#,
            r#"{"type":"approve","repository":"o/n","item_id":"i1"}"#,
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
