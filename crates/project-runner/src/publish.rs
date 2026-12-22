//! The calls that change anything through GitHub's API (`docs/specs/lead-runner.md`, phases C4 and C7):
//! opening the pull request for a job's pushed branch (`POST repos/{repo}/pulls`), and turning GitHub's own
//! auto-merge on or off for it (the GraphQL mutations `enablePullRequestAutoMerge` and
//! `disablePullRequestAutoMerge`). There is no merge, label or comment call in this crate. When auto-merge
//! may be on is decided in [`crate::auto_merge`].

use crate::credentials::Token;
use crate::github::{run, Reply, TIMEOUT};
use crate::settings::{Enabled, MergeMethod};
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
    let endpoint = format!("repos/{}/pulls", pr.repository);
    post(bin, &endpoint, token)
}

/// A `POST` with its body on standard input and the token in the environment.
fn post(bin: &Path, endpoint: &str, token: &Token) -> Command {
    let mut command = Command::new(bin);
    command
        .current_dir(std::env::temp_dir())
        .args(["api", "--method", "POST", "--hostname", "github.com"])
        .arg(endpoint)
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

/// What to do with a pull request's auto-merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch<'a> {
    /// Only while the pull request's head is still `head`.
    On {
        head: &'a str,
        method: MergeMethod,
    },
    Off,
}

/// The request body. Fixed wording; the two values go as variables, never into the query text.
fn switch_body(id: &str, to: Switch) -> Result<Vec<u8>, Refused> {
    let plain = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'='))
    };
    if !plain(id) {
        return Err(Refused("the pull request's id is not understood".into()));
    }
    let (query, variables) = match to {
        Switch::On { head, method } => {
            if !plain(head) {
                return Err(Refused("the commit is not understood".into()));
            }
            let method = match method {
                MergeMethod::Squash => "SQUASH",
                MergeMethod::Merge => "MERGE",
                MergeMethod::Rebase => "REBASE",
            };
            (
                "mutation($id:ID!,$head:GitObjectID!,$method:PullRequestMergeMethod!){\
                 enablePullRequestAutoMerge(input:{pullRequestId:$id,expectedHeadOid:$head,\
                 mergeMethod:$method}){pullRequest{id}}}",
                serde_json::json!({ "id": id, "head": head, "method": method }),
            )
        }
        Switch::Off => (
            "mutation($id:ID!){disablePullRequestAutoMerge(input:{pullRequestId:$id}){pullRequest{id}}}",
            serde_json::json!({ "id": id }),
        ),
    };
    Ok(
        serde_json::json!({ "query": query, "variables": variables })
            .to_string()
            .into_bytes(),
    )
}

fn switched(reply: Reply, id: &str, to: Switch) -> Result<(), Refused> {
    let field = match to {
        Switch::On { .. } => "enablePullRequestAutoMerge",
        Switch::Off => "disablePullRequestAutoMerge",
    };
    let done = match reply {
        Reply::Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|v| v["errors"].is_null() && v["data"][field]["pullRequest"]["id"] == id),
        _ => false,
    };
    if done {
        return Ok(());
    }
    Err(Refused(match to {
        Switch::On { .. } => "GitHub did not turn auto-merge on".into(),
        Switch::Off => "GitHub did not turn auto-merge off".into(),
    }))
}

/// Turns auto-merge on or off for the pull request with this node id. On only where the owner's settings
/// name the repository under `auto_merge`; off for any repository on the list.
pub fn auto_merge(
    enabled: &Enabled,
    repository: &str,
    id: &str,
    to: Switch,
    token: &Token,
) -> Result<(), Refused> {
    let allowed = enabled.allows(repository)
        && (to == Switch::Off || enabled.auto_merge(repository).is_some());
    if !allowed {
        return Err(Refused(
            "auto-merge is not turned on for this repository".into(),
        ));
    }
    let body = switch_body(id, to)?;
    let bin = project_core::git::find_bin("gh")
        .ok_or_else(|| Refused("the gh program was not found".into()))?;
    let reply = run(post(&bin, "graphql", token), Some(body), TIMEOUT);
    switched(reply, id, to)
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
    fn auto_merge_is_two_fixed_mutations_tied_to_the_head() {
        let on = Switch::On {
            head: "abc123",
            method: MergeMethod::Squash,
        };
        let sent: serde_json::Value =
            serde_json::from_slice(&switch_body("PR_kw1", on).unwrap()).unwrap();
        let query = sent["query"].as_str().unwrap();
        assert!(query.contains("enablePullRequestAutoMerge"), "{query}");
        assert!(query.contains("expectedHeadOid:$head"), "{query}");
        assert!(!query.contains("mergePullRequest") && !query.contains("abc123"));
        assert_eq!(sent["variables"]["head"], "abc123");
        assert_eq!(sent["variables"]["method"], "SQUASH");
        let off: serde_json::Value =
            serde_json::from_slice(&switch_body("PR_kw1", Switch::Off).unwrap()).unwrap();
        assert!(off["query"]
            .as_str()
            .unwrap()
            .contains("disablePullRequestAutoMerge"));
        for bad in ["", "a b", "a\"}", "{x}"] {
            assert!(switch_body(bad, Switch::Off).is_err(), "{bad}");
        }
        let args: Vec<_> = post(Path::new("gh"), "graphql", &Token::parse(FAKE).unwrap())
            .get_args()
            .map(|a| a.to_str().unwrap().to_string())
            .collect();
        assert_eq!(args[5..], ["graphql", "--input", "-"]);
    }

    #[test]
    fn auto_merge_counts_only_when_github_names_the_pull_request() {
        let ok = r#"{"data":{"disablePullRequestAutoMerge":{"pullRequest":{"id":"P1"}}}}"#;
        assert_eq!(switched(Reply::Ok(ok.into()), "P1", Switch::Off), Ok(()));
        for reply in [
            Reply::Ok("{}".into()),
            Reply::Ok(r#"{"errors":[{}],"data":null}"#.into()),
            Reply::Ok(ok.replace("P1", "P2")),
            Reply::Unreadable,
            Reply::NotFound,
        ] {
            assert!(switched(reply, "P1", Switch::Off).is_err());
        }
    }

    #[test]
    fn auto_merge_is_turned_on_only_where_the_settings_name_it() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(
            crate::settings::settings_file(data.path()),
            r#"{"enabled":true,"repositories":["o/a"]}"#,
        )
        .unwrap();
        let enabled = crate::settings::load(data.path()).unwrap();
        let token = Token::parse(FAKE).unwrap();
        let on = Switch::On {
            head: "abc",
            method: MergeMethod::Squash,
        };
        for (repo, to) in [("o/a", on), ("o/b", Switch::Off)] {
            let why = auto_merge(&enabled, repo, "P1", to, &token).unwrap_err().0;
            assert!(why.contains("not turned on"), "{why}");
        }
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
