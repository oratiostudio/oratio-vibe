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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Option<Request> {
        Request::parse(s)
    }

    #[test]
    fn the_fixed_set_is_accepted() {
        assert_eq!(parse(r#"{"type":"status"}"#), Some(Request::Status {}));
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
