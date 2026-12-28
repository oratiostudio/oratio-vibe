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
    /// The latest entries of the audit log. Reads only.
    Audit {},
    /// The unfinished items of a tracker file on a listed repository's default branch, so that the owner
    /// can read one before approving it. Reads GitHub only.
    Candidates {
        repository: String,
        file: String,
    },
    /// The control messages. None of them starts an agent.
    /// `approve` queues one item. `digest` is the one `candidates` gave with the text the owner read:
    /// an item or prompt that has changed since is refused.
    #[serde(rename_all = "camelCase")]
    Approve {
        repository: String,
        file: String,
        item_id: String,
        digest: String,
    },
    /// Puts a stopped job back in the queue.
    Start {
        job: i64,
    },
    /// No agent turn starts in the repository until `resume`. A running turn finishes.
    Pause {
        repository: String,
    },
    Resume {
        repository: String,
    },
    /// Parks one job, which ends its running turn.
    Stop {
        job: i64,
    },
    /// The owner's global stop, on and off.
    StopAll {},
    ResumeAll {},
}

impl Request {
    /// Whether the message asks for a change.
    pub fn is_control(&self) -> bool {
        !matches!(
            self,
            Request::Status {} | Request::Live {} | Request::Audit {} | Request::Candidates { .. }
        )
    }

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
        /// The global stop is on.
        #[serde(default)]
        stopped: bool,
        /// The repositories the settings file lists.
        #[serde(default)]
        repositories: Vec<String>,
        /// Those of them the owner paused.
        #[serde(default)]
        paused: Vec<String>,
        /// What each job may use. `None` from a runner that does not say.
        #[serde(default)]
        limits: Option<Limits>,
    },
    /// Newest first.
    Audit {
        entries: Vec<AuditRecord>,
        /// Older entries were left out.
        truncated: bool,
    },
    /// The control message took effect.
    Done {},
    /// What `candidates` found.
    Candidates {
        repository: String,
        file: String,
        /// The default branch it was read from.
        branch: String,
        /// SHA-256 of the dev-lead prompt an approval would bind to.
        prompt: String,
        items: Vec<Candidate>,
        /// Later items were left out.
        truncated: bool,
    },
}

/// One unfinished tracker row. Its text is in the answer only, never in the runner's records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub item_id: String,
    /// The whole row on one line, and its acceptance check, if it has one, on a second: all that an approval
    /// covers of the item.
    pub text: String,
    pub line: u32,
    pub section: String,
    /// `None` when the text cannot be shown in full as it is, so the item cannot be approved.
    pub digest: Option<String>,
}

/// One entry of the runner's audit log: fixed codes, ids and a repository name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRecord {
    pub id: i64,
    pub at: i64,
    pub action: String,
    /// `None` for what the owner did to a repository or to everything.
    pub job: Option<i64>,
    pub repository: Option<String>,
    pub state: Option<String>,
    pub reason: Option<String>,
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
    /// The runner could not read or write its own records.
    Unavailable,
    /// There is no such job, or its state does not allow it.
    NotPossible,
    /// No usable token is stored in the OS keychain.
    NoToken,
    /// The tracker file or the dev-lead prompt could not be read from the default branch.
    Unreadable,
    /// The item or the prompt is no longer what the owner was shown.
    Changed,
    /// The item already has a job that is not done.
    Duplicate,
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
    /// The state a stopped job was in before it stopped.
    #[serde(default)]
    pub stopped_at: Option<String>,
}

/// What every job may use, over all its attempts and further turns. The limit on cost is left out: a dollar figure is
/// shown only behind the app's cost switches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub attempts: u32,
    pub further_turns: u32,
    /// Without cache reads.
    pub tokens: u64,
    pub turns: u64,
    pub minutes: u64,
}

/// What one job used of them. Its time is counted while an agent works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    pub attempts: u32,
    pub further_turns: u32,
    pub tokens: u64,
    pub turns: u64,
    pub seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveJob {
    pub job: JobSummary,
    pub created_at: i64,
    /// `None` when no agent reported anything for the job.
    pub feed: Option<Feed>,
    /// The tool of the job's last turn, by the name of the runner's adapter.
    #[serde(default)]
    pub tool: Option<String>,
    /// The model that turn's agent named.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub used: Option<Used>,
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
            parse(
                r#"{"type":"approve","repository":"o/n","file":"ROADMAP.md","itemId":"i1","digest":"ab"}"#
            ),
            Some(Request::Approve {
                repository: "o/n".into(),
                file: "ROADMAP.md".into(),
                item_id: "i1".into(),
                digest: "ab".into()
            })
        );
        for text in [
            r#"{"type":"candidates","repository":"o/n","file":"ROADMAP.md"}"#,
            r#"{"type":"start","job":1}"#,
            r#"{"type":"pause","repository":"o/n"}"#,
            r#"{"type":"stop","job":1}"#,
            r#"{"type":"resume","repository":"o/n"}"#,
            r#"{"type":"stopAll"}"#,
            r#"{"type":"resumeAll"}"#,
        ] {
            assert!(parse(text).is_some(), "{text}");
        }
    }

    #[test]
    fn only_the_reads_are_not_controls() {
        for (text, control) in [
            (r#"{"type":"status"}"#, false),
            (r#"{"type":"live"}"#, false),
            (r#"{"type":"audit"}"#, false),
            (
                r#"{"type":"candidates","repository":"o/n","file":"a.md"}"#,
                false,
            ),
            (r#"{"type":"stop","job":1}"#, true),
            (r#"{"type":"resumeAll"}"#, true),
        ] {
            assert_eq!(parse(text).unwrap().is_control(), control, "{text}");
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
            r#"{"type":"stopAll","job":1}"#,
            r#"{"type":"resume"}"#,
            r#"{"type":"status"}{}"#,
            r#"{"type":"status","type":"status"}"#,
            r#"{"type":"stop"}"#,
            r#"{"type":"stop","job":"1"}"#,
            r#"{"type":"stop","job":1,"job":2}"#,
            r#"{"type":"stop","job":1,"force":true}"#,
            r#"{"type":"start","job":1.5}"#,
            r#"{"type":"approve","repository":"o/n","item_id":"i1"}"#,
            // An approval names what was read.
            r#"{"type":"approve","repository":"o/n","itemId":"i1"}"#,
            r#"{"type":"approve","repository":"o/n","file":"a.md","itemId":"i1"}"#,
            r#"{"type":"candidates","repository":"o/n"}"#,
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
