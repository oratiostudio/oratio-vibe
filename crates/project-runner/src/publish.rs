//! The one call that changes anything through GitHub's API: opening the pull request for a job's pushed
//! branch (`docs/specs/lead-runner.md`, phase C4). `POST repos/{repo}/pulls` and nothing else: there is no
//! merge, label, comment or auto-merge call in this crate.

use crate::credentials::Token;
use crate::github::{run, Reply, TIMEOUT};
use crate::settings::Enabled;
use crate::worktree::Refused;
use std::path::Path;
use std::process::{Command, Stdio};

/// What a pull request is opened with. Fixed wording and ids only; no tracker or agent text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPullRequest {
    /// `owner/name`, already validated.
    pub repository: String,
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
}

fn command(bin: &Path, pr: &NewPullRequest, token: &Token) -> Command {
    let mut command = Command::new(bin);
    command
        .current_dir(std::env::temp_dir())
        .args(["api", "--method", "POST", "--hostname", "github.com"])
        .arg(format!("repos/{}/pulls", pr.repository))
        .args(["--input", "-"])
        .env("GH_TOKEN", token.expose())
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG")
        .env_remove("DEBUG")
        .env_remove("CLICOLOR_FORCE")
        .env_remove("GH_FORCE_TTY")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn body(pr: &NewPullRequest) -> Vec<u8> {
    serde_json::json!({
        "title": pr.title,
        "head": pr.head,
        "base": pr.base,
        "body": pr.body,
        "maintainer_can_modify": false,
    })
    .to_string()
    .into_bytes()
}

/// Opens the pull request and returns its number, only for a repository on the runner's list.
pub fn open(enabled: &Enabled, pr: &NewPullRequest, token: &Token) -> Result<u32, Refused> {
    if !enabled.allows(&pr.repository) {
        return Err(Refused("the repository is not on the runner's list".into()));
    }
    let bin = project_core::git::find_bin("gh")
        .ok_or_else(|| Refused("the gh program was not found".into()))?;
    let reply = run(command(&bin, pr, token), Some(body(pr)), TIMEOUT);
    number(reply)
}

fn number(reply: Reply) -> Result<u32, Refused> {
    let Reply::Ok(text) = reply else {
        return Err(Refused("GitHub did not open the pull request".into()));
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["number"].as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| Refused("GitHub did not say which pull request it opened".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "test_token_0000000000000000";

    fn request() -> NewPullRequest {
        NewPullRequest {
            repository: "o/a".into(),
            head: "queue/add-thing-j1a1".into(),
            base: "main".into(),
            title: "t".into(),
            body: "b".into(),
        }
    }

    #[test]
    fn one_post_to_pulls_with_the_token_in_the_environment_only() {
        let command = command(Path::new("gh"), &request(), &Token::parse(FAKE).unwrap());
        let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "api",
                "--method",
                "POST",
                "--hostname",
                "github.com",
                "repos/o/a/pulls",
                "--input",
                "-"
            ]
        );
        assert!(command
            .get_envs()
            .any(|(k, v)| k == "GH_TOKEN" && v.is_some_and(|v| v == FAKE)));
        let sent: serde_json::Value = serde_json::from_slice(&body(&request())).unwrap();
        assert_eq!(sent["head"], "queue/add-thing-j1a1");
        assert_eq!(sent["base"], "main");
    }

    #[test]
    fn nothing_is_opened_for_a_repository_that_is_not_listed() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(
            crate::settings::settings_file(data.path()),
            r#"{"enabled":true,"repositories":["o/other"]}"#,
        )
        .unwrap();
        let enabled = crate::settings::load(data.path()).unwrap();
        let token = Token::parse(FAKE).unwrap();
        let why = open(&enabled, &request(), &token).unwrap_err().0;
        assert!(why.contains("not on the runner's list"), "{why}");
    }

    #[test]
    fn only_a_number_counts_as_opened() {
        assert_eq!(number(Reply::Ok(r#"{"number":7}"#.into())), Ok(7));
        for reply in [
            Reply::Ok("{}".into()),
            Reply::Ok(r#"{"number":0}"#.into()),
            Reply::NotFound,
            Reply::Unreadable,
        ] {
            assert!(number(reply).is_err());
        }
    }
}
