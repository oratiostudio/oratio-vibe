//! What every button that starts a coding session goes through: the session is asked to name itself in its pull request,
//! the tool is opened, and what happened is one line in the project's permanent record, also when it failed.

use crate::guard;
use crate::launch::{self, clean_prompt, Launched, SessionId, Tool};
use project_core::launches::{self, Launch};
use std::path::Path;

/// The longest prompt that a launcher passes on (see [`clean_prompt`]).
const MAX_PROMPT: usize = 4000;

/// Opens a tool in a folder with a prompt: [`open`], or a stand-in in the tests.
type Open<'a> = &'a dyn Fn(&Path, Tool, &str, Option<&SessionId>, &str) -> Result<Launched, String>;

/// The prompt with the request for the run line at its end, where a long prompt cannot cut it off.
pub fn with_run_line(prompt: &str, id: &str) -> String {
    let ask = launches::ask(id);
    let room = MAX_PROMPT - ask.chars().count() - 1;
    let prompt: String = clean_prompt(prompt).chars().take(room).collect();
    format!("{} {ask}", prompt.trim_end()).trim().to_string()
}

/// Open `tool` in `dir` with `prompt` and save it to the record of the project there. `launch` holds what is known
/// before: its id, where it came from, its items and its hand-off.
pub fn start(
    data_dir: Result<&Path, String>,
    dir: &Path,
    (tool, program): (Tool, &str),
    prompt: String,
    mut launch: Launch,
    now: i64,
    open: Open,
) -> Result<Launched, String> {
    let prompt = launch::given_prompt(tool, program, &prompt);
    let mut session = (tool == Tool::Claude).then(SessionId::new);
    // A guard that cannot be put in place is a failed start, recorded like any other.
    let mut refused = None;
    if tool == Tool::Claude {
        match guard::prepare(data_dir.as_ref().ok().copied(), dir) {
            Ok(Some(file)) => session = session.map(|s| s.with_settings(&file)),
            Ok(None) => {}
            Err(why) => refused = Some(why),
        }
    }
    let opened = match refused {
        Some(why) => Err(why),
        None => open(dir, tool, program, session.as_ref(), &prompt),
    };
    launch.tool = Some(tool.id().into());
    launch.result = match &opened {
        Ok(l) if l.launched => "started",
        Ok(_) => "notStarted",
        Err(_) => "failed",
    }
    .into();
    launch.prompt_sha256 = Some(launches::sha256(&prompt));
    launch.session_id = session.map(|s| s.as_str().to_string());
    let unsaved = save(data_dir, dir, launch, now);
    let mut opened = opened?;
    opened.record_warning = unsaved;
    opened.prompt = prompt;
    Ok(opened)
}

/// Save one launch. Returns why it was not saved: the session itself stands.
pub fn save(
    data_dir: Result<&Path, String>,
    dir: &Path,
    launch: Launch,
    now: i64,
) -> Option<String> {
    data_dir
        .and_then(|data| launches::record(data, dir, launch, now))
        .err()
        .map(|e| format!("Not saved to the record: {e}"))
}

/// The launcher of this computer.
pub fn open(
    dir: &Path,
    tool: Tool,
    program: &str,
    session: Option<&SessionId>,
    prompt: &str,
) -> Result<Launched, String> {
    launch::launch(
        dir,
        tool,
        program,
        session,
        prompt,
        &project_core::git::find_bin,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_core::{launches::page, Project};

    fn fixture() -> (tempfile::TempDir, Project) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("app");
        std::fs::create_dir_all(dir.join(".github")).unwrap();
        let project = Project {
            path: dir.to_string_lossy().into_owned(),
            ..Project::default()
        };
        (t, project)
    }

    fn opened(launched: bool) -> Launched {
        Launched {
            launched,
            ..Launched::default()
        }
    }

    #[test]
    fn each_start_is_one_line_and_a_failed_one_is_recorded_as_failed() {
        let (t, p) = fixture();
        let data = t.path().join("data");
        let dir = Path::new(&p.path);
        let go = |tool: Tool, answer: &dyn Fn() -> Result<Launched, String>| {
            let launch = Launch {
                id: launches::new_id(),
                from: "item".into(),
                items: vec!["Q1".into()],
                ..Launch::default()
            };
            let prompt = with_run_line("secret words", &launch.id);
            let seen = std::cell::RefCell::new(None);
            let out = start(
                Ok(&data),
                dir,
                (tool, "x"),
                prompt.clone(),
                launch,
                1_773_100_800,
                &|_, _, _, session, given| {
                    assert_eq!(given, prompt);
                    *seen.borrow_mut() = session.map(|s| s.as_str().to_string());
                    answer()
                },
            );
            (out, seen.into_inner(), prompt)
        };
        let (ok, session, prompt) = go(Tool::Claude, &|| Ok(opened(true)));
        let ok = ok.unwrap();
        assert_eq!(
            (ok.prompt.as_str(), &ok.record_warning),
            (prompt.as_str(), &None)
        );
        assert!(session.is_some());
        let (pasted, none, _) = go(Tool::Codex, &|| Ok(opened(false)));
        assert!(pasted.is_ok() && none.is_none());
        let (failed, none, _) = go(Tool::ClaudeDesktop, &|| Err("no such file".into()));
        assert_eq!((failed.unwrap_err().as_str(), none), ("no such file", None));

        let page = page(&data, &p, 0);
        let said: Vec<_> = page
            .sessions
            .iter()
            .map(|s| (s.launch.tool.as_deref().unwrap(), s.launch.result.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("claude-desktop", "failed"),
                ("codex", "notStarted"),
                ("claude", "started")
            ]
        );
        let first = &page.sessions[2].launch;
        assert_eq!(first.session_id, session);
        assert_eq!(first.prompt_sha256, Some(launches::sha256(&prompt)));
        let file = std::fs::read_dir(data.join("record"))
            .unwrap()
            .flatten()
            .find(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(!text.contains("secret words") && !text.contains("no such file"));
    }

    #[test]
    fn the_guard_goes_with_a_claude_start_and_stops_one_it_cannot_cover() {
        let (t, p) = fixture();
        let data = t.path().join("data");
        let dir = Path::new(&p.path);
        project_core::exposure::set_session_guard(&data, &p.path, true).unwrap();
        let go = |expect_open: bool| {
            let launch = Launch {
                id: launches::new_id(),
                from: "project".into(),
                ..Launch::default()
            };
            start(
                Ok(&data),
                dir,
                (Tool::Claude, "x"),
                "hi".into(),
                launch,
                0,
                &|_, _, _, session, _| {
                    assert!(expect_open);
                    let args = Tool::Claude.args(session);
                    assert!(args.contains(&"--settings"), "{args:?}");
                    Ok(opened(true))
                },
            )
        };
        assert!(go(true).is_ok());
        std::fs::write(project_core::exposure::session_guard_file(&data), "[").unwrap();
        assert!(go(false).is_err());
        let results: Vec<_> = page(&data, &p, 0)
            .sessions
            .iter()
            .map(|s| s.launch.result.clone())
            .collect();
        assert!(results.contains(&"failed".to_string()), "{results:?}");
    }

    #[test]
    fn a_start_that_cannot_be_recorded_still_stands_and_says_so() {
        let (_t, p) = fixture();
        let out = start(
            Err("no data folder".into()),
            Path::new(&p.path),
            (Tool::Codex, "x"),
            "hi".into(),
            Launch::default(),
            0,
            &|_, _, _, _, _| Ok(opened(true)),
        )
        .unwrap();
        assert!(out.launched && out.record_warning.unwrap().contains("no data folder"));
    }

    #[test]
    fn the_run_line_survives_a_long_prompt_and_the_launchers_own_cleaning() {
        let id = launches::new_id();
        for prompt in ["", "short", "-x", &"word ".repeat(3000), &"é".repeat(9000)] {
            let full = with_run_line(prompt, &id);
            assert!(full.ends_with(&launches::run_line(&id)), "{full}");
            assert!(full.chars().count() <= MAX_PROMPT);
            assert_eq!(
                clean_prompt(&full),
                full,
                "what is hashed is what is passed on"
            );
        }
        assert!(with_run_line("-x", &id).starts_with("Task: -x "));
    }
}
