//! Who can see a project's repository: what the manifest says, what GitHub says, and the one rule that combines them.
//! It decides what is masked and withheld, and lets the app warn before cost data is pushed somewhere public.
//! Read-only: `git remote get-url` and, when allowed, `gh repo view`.

use crate::git::{find_bin, run, run_timeout};
use crate::manifest::{ManifestState, Visibility};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long an answer from GitHub is reused, so a rescan does not ask again for every repository.
const TTL: Duration = Duration::from_secs(300);
const TIMEOUT_SECS: u64 = 12;

/// Fail closed: public only when nothing says otherwise. `github` is `Unknown` when GitHub was not asked or did not
/// confirm anything; then the manifest alone decides, as it always did. A manifest that cannot be read might have said
/// private, so GitHub's "public" does not override it.
pub fn combined(manifest: &ManifestState, github: Visibility) -> Visibility {
    let declared = match manifest {
        ManifestState::Valid(m) => m.visibility,
        _ => Visibility::Unknown,
    };
    let either = |v| declared == v || github == v;
    if either(Visibility::Private) {
        Visibility::Private
    } else if either(Visibility::Internal) {
        Visibility::Internal
    } else if matches!(manifest, ManifestState::Invalid(_)) {
        Visibility::Unknown
    } else if either(Visibility::Public) {
        Visibility::Public
    } else {
        Visibility::Unknown
    }
}

/// `owner/name` of a remote whose host is exactly github.com, or ssh.github.com, its address for SSH over the HTTPS port. An SSH alias, a local path or a look-alike host is `None`.
pub fn github_repo(remote: &str) -> Option<String> {
    let r = remote.trim();
    let path = match r.split_once("://") {
        Some((scheme, rest)) => {
            if !matches!(scheme, "https" | "http" | "ssh" | "git") {
                return None;
            }
            let (authority, path) = rest.split_once('/')?;
            let host = authority.rsplit('@').next()?.split(':').next()?;
            let over_https = scheme == "ssh" && host.eq_ignore_ascii_case("ssh.github.com");
            (over_https || host.eq_ignore_ascii_case("github.com")).then_some(path)?
        }
        None => {
            let (authority, path) = r.split_once(':')?;
            // a slash before the colon makes it a local path to git, whatever it looks like
            if authority.contains('/') {
                return None;
            }
            let host = authority.rsplit('@').next()?;
            host.eq_ignore_ascii_case("github.com").then_some(path)?
        }
    };
    let path = path.trim_end_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

/// GitHub's `visibility` field. Anything but the three known words is no answer.
pub(crate) fn parse_visibility(out: &str) -> Visibility {
    match out.trim().to_ascii_uppercase().as_str() {
        "PUBLIC" => Visibility::Public,
        "PRIVATE" => Visibility::Private,
        "INTERNAL" => Visibility::Internal,
        _ => Visibility::Unknown,
    }
}

type Seen = Mutex<HashMap<String, (Instant, Visibility)>>;

fn ask(gh: &Path, remote: &str, seen: &Seen, ttl: Duration) -> Visibility {
    let Some(repo) = github_repo(remote) else {
        return Visibility::Unknown;
    };
    let key = repo.to_ascii_lowercase();
    let last = seen.lock().ok().and_then(|m| m.get(&key).copied());
    if let Some((at, v)) = last {
        if at.elapsed() < ttl {
            return v;
        }
    }
    let full = format!("github.com/{repo}");
    let args = [
        "repo",
        "view",
        &full,
        "--json",
        "visibility",
        "--jq",
        ".visibility",
    ];
    let answer = run_timeout(gh, &std::env::temp_dir(), &args, TIMEOUT_SECS)
        .map_or(Visibility::Unknown, |o| parse_visibility(&o));
    if answer != Visibility::Unknown {
        if let Ok(mut m) = seen.lock() {
            m.insert(key, (Instant::now(), answer));
        }
        return answer;
    }
    // no answer now: an old "not public" still holds, an old "public" does not
    match last {
        Some((_, v @ (Visibility::Private | Visibility::Internal))) => v,
        _ => Visibility::Unknown,
    }
}

/// What GitHub says about the repository behind `remote`; `Unknown` when it cannot confirm. Uses the network, so call
/// it only when the owner has GitHub lookups on.
pub(crate) fn github_visibility(remote: &str) -> Visibility {
    static SEEN: OnceLock<Seen> = OnceLock::new();
    match find_bin("gh") {
        Some(gh) => ask(&gh, remote, SEEN.get_or_init(Default::default), TTL),
        None => Visibility::Unknown,
    }
}

/// Every address `origin` fetches from and pushes to can be a different repository. Any private or internal one decides;
/// "public" needs all of them confirmed public.
fn across_origin(root: &Path, ask: impl Fn(&str) -> Visibility) -> Visibility {
    let mut addresses: Vec<String> = Vec::new();
    for direction in [&[] as &[&str], &["--push"]] {
        let args = [&["remote", "get-url", "--all"], direction, &["origin"]].concat();
        let Ok(out) = run(root, &args) else {
            return Visibility::Unknown;
        };
        let mut urls = out.lines().filter(|l| !l.trim().is_empty()).peekable();
        if urls.peek().is_none() {
            return Visibility::Unknown;
        }
        addresses.extend(urls.map(String::from));
    }
    // most repositories push to where they fetch from: ask once
    addresses.sort();
    addresses.dedup();
    let answers: Vec<Visibility> = addresses.iter().map(|a| ask(a)).collect();
    if answers.contains(&Visibility::Private) {
        Visibility::Private
    } else if answers.contains(&Visibility::Internal) {
        Visibility::Internal
    } else if answers.iter().all(|a| *a == Visibility::Public) {
        Visibility::Public
    } else {
        Visibility::Unknown
    }
}

/// What GitHub says about the checkout at `root`, going by its `origin`. Uses the network, as [`github_visibility`] does.
pub fn origin_visibility(root: &Path) -> Visibility {
    origin_visibility_while(root, &|| true)
}

/// The same, asking nothing more once `go` says no.
pub(crate) fn origin_visibility_while(root: &Path, go: &dyn Fn() -> bool) -> Visibility {
    across_origin(root, |url| match go() {
        true => github_visibility(url),
        false => Visibility::Unknown,
    })
}

/// `private` | `internal` | `public` | `unknown` | `none` (no remote: nothing is pushed anywhere).
pub fn remote_visibility(root: &Path, use_gh: bool) -> &'static str {
    let Ok(url) = run(root, &["remote", "get-url", "origin"]) else {
        return "none";
    };
    if url.trim().is_empty() {
        return "none";
    }
    if !use_gh {
        return "unknown";
    }
    match origin_visibility(root) {
        Visibility::Public => "public",
        Visibility::Private => "private",
        Visibility::Internal => "internal",
        Visibility::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_over_the_https_port_is_github_too() {
        let repo = |url| github_repo(url).as_deref() == Some("a/b");
        assert!(repo("ssh://git@ssh.github.com:443/a/b.git"));
        assert!(!repo("https://ssh.github.com/a/b.git"));
        assert!(!repo("ssh://git@ssh.github.com.evil.example/a/b.git"));
        assert!(!repo("ssh://git@my-ssh.github.com/a/b.git"));
    }

    #[test]
    fn nothing_is_asked_once_told_to_stop() {
        let t = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-q"] as &[&str],
            &["remote", "add", "origin", "https://github.com/a/b.git"],
            &[
                "remote",
                "set-url",
                "--push",
                "origin",
                "https://github.com/a/c.git",
            ],
        ] {
            run(t.path(), args).unwrap();
        }
        let asked = std::cell::Cell::new(0);
        let go = || {
            asked.set(asked.get() + 1);
            false
        };
        assert_eq!(origin_visibility_while(t.path(), &go), Visibility::Unknown);
        assert_eq!(asked.get(), 2, "before each address");
    }

    fn says(v: Visibility) -> ManifestState {
        ManifestState::Valid(crate::manifest::Manifest {
            schema: 1,
            org: None,
            role: None,
            visibility: v,
            trackers: vec![],
            links: vec![],
        })
    }

    #[test]
    fn a_repository_is_public_only_when_nothing_says_otherwise() {
        use Visibility::{Internal, Private, Public, Unknown};
        let absent = ManifestState::Absent;
        let bad = ManifestState::Invalid("x".into());
        for (manifest, github, want) in [
            (&absent, Public, Public),
            (&absent, Private, Private),
            (&absent, Internal, Internal),
            (&absent, Unknown, Unknown),
            (&says(Unknown), Public, Public),
            (&says(Public), Private, Private),
            (&says(Public), Internal, Internal),
            (&says(Public), Unknown, Public),
            (&says(Private), Public, Private),
            (&says(Private), Internal, Private),
            (&says(Internal), Public, Internal),
            (&says(Internal), Private, Private),
            (&bad, Public, Unknown),
            (&bad, Private, Private),
        ] {
            assert_eq!(combined(manifest, github), want, "{manifest:?} {github:?}");
        }
    }

    #[test]
    fn only_the_three_known_words_are_an_answer() {
        assert_eq!(parse_visibility("PUBLIC\n"), Visibility::Public);
        assert_eq!(parse_visibility("PRIVATE"), Visibility::Private);
        assert_eq!(parse_visibility("internal"), Visibility::Internal);
        for no in ["", "null", "false", "SECRET"] {
            assert_eq!(parse_visibility(no), Visibility::Unknown, "{no}");
        }
    }

    #[test]
    fn only_a_github_com_remote_is_looked_up() {
        for url in [
            "https://github.com/acme/api",
            "https://user@github.com/acme/api.git",
            "git@github.com:acme/api.git",
            "ssh://git@github.com:22/acme/api/",
        ] {
            assert_eq!(github_repo(url).as_deref(), Some("acme/api"), "{url}");
        }
        for url in [
            "https://notgithub.com/acme/api",
            "https://github.com.example.invalid/acme/api",
            "https://example.invalid/github.com/acme/api",
            "git@alias:acme/api",
            "/srv/github.com/acme/api",
            "file:///srv/github.com/acme/api",
            "https://github.com/acme",
            "https://github.com/acme/api/extra",
            "git@github.com:-x/api",
            "/srv/@github.com:acme/api",
            "./x@github.com:acme/api",
        ] {
            assert_eq!(github_repo(url), None, "{url}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn answers_are_cached_and_a_failure_never_opens_anything() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let (gh, answer, log) = (
            t.path().join("gh"),
            t.path().join("answer"),
            t.path().join("log"),
        );
        std::fs::write(
            &gh,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\ncat '{}'\n",
                log.display(),
                answer.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let calls = || std::fs::read_to_string(&log).unwrap_or_default();
        let url = "git@github.com:acme/api.git";
        let (seen, long, none) = (Seen::default(), Duration::from_secs(60), Duration::ZERO);

        std::fs::write(&answer, "PUBLIC\n").unwrap();
        assert_eq!(ask(&gh, url, &seen, long), Visibility::Public);
        assert_eq!(ask(&gh, url, &seen, long), Visibility::Public);
        assert_eq!(
            calls(),
            "repo view github.com/acme/api --json visibility --jq .visibility\n"
        );
        // gh stops answering: the old "public" is not trusted past its time
        std::fs::remove_file(&answer).unwrap();
        assert_eq!(ask(&gh, url, &seen, none), Visibility::Unknown);
        std::fs::write(&answer, "INTERNAL").unwrap();
        assert_eq!(ask(&gh, url, &seen, none), Visibility::Internal);
        std::fs::remove_file(&answer).unwrap();
        assert_eq!(ask(&gh, url, &seen, none), Visibility::Internal);
    }

    #[test]
    fn origin_is_public_only_when_every_address_it_uses_is() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let git = |a: &[&str]| {
            assert!(std::process::Command::new("git")
                .args(a)
                .current_dir(d)
                .output()
                .unwrap()
                .status
                .success())
        };
        // the repository's name stands for GitHub's answer
        let ask = |url: &str| parse_visibility(url.rsplit('/').next().unwrap());
        let at = |name: &str| format!("https://example.invalid/acme/{name}");
        git(&["init", "-q"]);
        assert_eq!(across_origin(d, ask), Visibility::Unknown, "no origin");
        git(&["remote", "add", "origin", &at("public")]);
        assert_eq!(across_origin(d, ask), Visibility::Public);
        for (push, want) in [
            ("private", Visibility::Private),
            ("internal", Visibility::Internal),
            ("unsure", Visibility::Unknown),
            ("public", Visibility::Public),
        ] {
            git(&["config", "remote.origin.pushurl", &at(push)]);
            assert_eq!(across_origin(d, ask), want, "{push}");
        }
        git(&["config", "--add", "remote.origin.pushurl", &at("private")]);
        assert_eq!(across_origin(d, ask), Visibility::Private);
    }

    #[test]
    fn no_remote_and_non_github_remotes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let git = |a: &[&str]| {
            assert!(std::process::Command::new("git")
                .args(a)
                .current_dir(d)
                .output()
                .unwrap()
                .status
                .success())
        };
        git(&["init", "-q"]);
        assert_eq!(remote_visibility(d, true), "none");
        git(&["remote", "add", "origin", "https://example.invalid/x/y.git"]);
        assert_eq!(remote_visibility(d, true), "unknown");
        git(&[
            "remote",
            "set-url",
            "origin",
            "https://github.com/example/y.git",
        ]);
        assert_eq!(
            remote_visibility(d, false),
            "unknown",
            "gh is not asked when the owner turned it off"
        );
    }
}
