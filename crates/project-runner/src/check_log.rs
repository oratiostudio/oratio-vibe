//! Why a required check failed, for the agent that is to repair it: the end of the job's log on GitHub Actions. It is text
//! printed by whatever ran in that job, the agent's code included, so it is data: cleaned and capped here, and delimited by the adapter. It is never stored.

use crate::auto_merge::ACTIONS_APP;
use crate::github::{GitHub, Reply};
use crate::store::is_unsafe_to_show;
use serde_json::Value;

/// All the logs of one turn together, in bytes. With the names it stays within what an adapter takes.
const MAX_LOGS: usize = 6000;
/// Logs read for one turn, and checks named.
const MAX_READ: usize = 3;
const MAX_NAMED: usize = 8;
const MAX_NAME: usize = 100;

/// A required check that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    pub name: String,
    /// The job on GitHub Actions, whose id is that of its check run.
    pub job: Option<u64>,
}

impl Failed {
    /// `runs` are the check runs of this name that failed.
    pub fn new<'a>(name: &str, runs: impl Iterator<Item = &'a Value>) -> Failed {
        Failed {
            name: name.to_string(),
            job: runs
                .filter(|r| r["app"]["id"].as_i64() == Some(ACTIONS_APP))
                .filter_map(|r| r["id"].as_u64())
                .max(),
        }
    }
}

/// What the agent is told, and the names of the checks whose log could not be read.
pub(crate) fn explain(gh: &dyn GitHub, repo: &str, failed: &[Failed]) -> (String, Vec<String>) {
    let with_log = failed.iter().filter(|f| f.job.is_some()).count();
    let share = MAX_LOGS / with_log.clamp(1, MAX_READ);
    let mut text = String::from("These required checks fail on the pull request:\n");
    let mut unread = Vec::new();
    let mut read = 0;
    for f in failed.iter().take(MAX_NAMED) {
        let name = clean(&f.name).replace('\n', " ");
        let name = start(&name, MAX_NAME);
        let Some(job) = f.job else {
            text.push_str(&format!(
                "- {name}: not a GitHub Actions job, so its log is not here\n"
            ));
            continue;
        };
        if read == MAX_READ {
            text.push_str(&format!("- {name}: its log is left out\n"));
            continue;
        }
        read += 1;
        let log = match gh.log(&format!("repos/{repo}/actions/jobs/{job}/logs")) {
            Reply::Ok(log) => why(&log, share),
            _ => String::new(),
        };
        if log.is_empty() {
            unread.push(name.to_string());
            text.push_str(&format!("- {name}: its log could not be read\n"));
        } else {
            text.push_str(&format!("- {name}: the end of its log:\n{log}\n"));
        }
    }
    if failed.len() > MAX_NAMED {
        text.push_str(&format!("- and {} more\n", failed.len() - MAX_NAMED));
    }
    (text, unread)
}

/// The last part of a log up to the error that ended the job: what follows is the job tidying up.
fn why(log: &str, max: usize) -> String {
    let lines: Vec<&str> = log.lines().map(without_time).collect();
    let last = lines
        .iter()
        .rposition(|l| l.starts_with("##[error]"))
        .map_or(lines.len(), |n| n + 1);
    let cleaned = clean(&lines[..last].join("\n"));
    let kept: Vec<&str> = cleaned
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    end(&kept.join("\n"), max).trim().to_string()
}

/// Each line starts with the time, such as `2026-12-24T05:26:58.6776120Z `.
fn without_time(line: &str) -> &str {
    let line = line.trim_start_matches('\u{feff}');
    match line.split_once(' ') {
        Some((time, rest))
            if (20..=30).contains(&time.len())
                && time.ends_with('Z')
                && time.as_bytes()[10] == b'T'
                && time.starts_with(|c: char| c.is_ascii_digit()) =>
        {
            rest
        }
        _ => line,
    }
}

/// Without terminal codes and characters that cannot be seen. Lines stay.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // A control sequence ends with a letter or one of a few signs.
                Some('[') => {
                    while chars.next_if(|c| matches!(c, ' '..='?')).is_some() {}
                    chars.next_if(|c| matches!(c, '@'..='~'));
                }
                // A title or a link ends with a bell or `ESC \\`, and on its line in any case.
                Some(']') => {
                    while let Some(c) = chars.next_if(|c| *c != '\n') {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                Some('\n') => out.push('\n'),
                _ => {}
            },
            '\n' => out.push('\n'),
            '\t' | '\r' => out.push(' '),
            c if is_unsafe_to_show(c) || is_invisible(c) => {}
            c => out.push(c),
        }
    }
    out
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

fn start(s: &str, max: usize) -> &str {
    let mut at = max.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    &s[..at]
}

fn end(s: &str, max: usize) -> &str {
    let mut at = s.len().saturating_sub(max);
    while !s.is_char_boundary(at) {
        at += 1;
    }
    &s[at..]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from a failed job of this repository's own CI, shortened.
    const RECORDED: &str = include_str!("../tests/data/failed-job.log");

    struct Logs(Reply);
    impl GitHub for Logs {
        fn get(&self, _: &str) -> Reply {
            panic!("only the log is read")
        }
        fn raw(&self, _: &str) -> Reply {
            panic!("only the log is read")
        }
        fn log(&self, endpoint: &str) -> Reply {
            assert!(endpoint.starts_with("repos/o/a/actions/jobs/"));
            self.0.clone()
        }
    }

    fn failed(n: usize, job: Option<u64>) -> Vec<Failed> {
        (0..n)
            .map(|i| Failed {
                name: format!("test {i}"),
                job,
            })
            .collect()
    }

    #[test]
    fn a_recorded_log_gives_the_tests_own_message_and_no_tidying_up() {
        let (text, unread) = explain(
            &Logs(Reply::Ok(RECORDED.into())),
            "o/a",
            &failed(1, Some(5)),
        );
        assert!(unread.is_empty());
        assert!(text.contains("panicked at"), "{text}");
        assert!(text.contains("test result: FAILED."), "{text}");
        assert!(text
            .trim_end()
            .ends_with("Process completed with exit code 101."));
        assert!(!text.contains("Post job cleanup") && !text.contains("2026-12-24T"));
        assert!(!text.contains('\u{1b}') && !text.contains("[1m"), "{text}");
    }

    #[test]
    fn a_log_that_is_missing_refused_empty_or_from_another_app_is_said_to_be() {
        for reply in [
            Reply::NotFound,
            Reply::Unreadable,
            Reply::Ok("\u{feff}\n \n".into()),
        ] {
            let (text, unread) = explain(&Logs(reply), "o/a", &failed(1, Some(5)));
            assert!(text.contains("test 0: its log could not be read"), "{text}");
            assert_eq!(unread, ["test 0"]);
        }
        let (text, unread) = explain(&Logs(Reply::NotFound), "o/a", &failed(1, None));
        assert!(text.contains("not a GitHub Actions job") && unread.is_empty());
    }

    #[test]
    fn however_much_failed_it_fits_what_an_adapter_takes() {
        let log = "\u{20ac}".repeat(90_000);
        for n in [1, 2, 3, 40] {
            let mut all = failed(n, Some(5));
            for f in &mut all {
                f.name = "\u{20ac}".repeat(500);
            }
            let (text, _) = explain(&Logs(Reply::Ok(log.clone())), "o/a", &all);
            assert!(text.len() <= 8 * 1024, "{n}: {}", text.len());
            assert!(text.len() > 5000);
        }
    }

    #[test]
    fn codes_and_hidden_characters_are_taken_out() {
        for (dirty, plain) in [
            ("\u{1b}[1;31mred\u{1b}[0m text", "red text"),
            (
                "\u{1b}]8;;https://x.example\u{1b}\\link\u{1b}]8;;\u{7} on",
                "link on",
            ),
            ("\u{1b}]0;never closed\nnext", "\nnext"),
            ("a\u{200b}b\u{202e}c\u{e0041}d\u{0}e\u{feff}", "abcde"),
            ("a\tb\rc", "a b c"),
            ("end \u{1b}[", "end "),
        ] {
            assert_eq!(clean(dirty), plain, "{dirty:?}");
        }
    }

    #[test]
    fn only_a_failed_actions_job_has_a_log() {
        let runs: Value = serde_json::from_str(
            r#"[{"id":4,"app":{"id":15368}},{"id":9,"app":{"id":15368}},{"id":11,"app":{"id":2}},{"id":"12","app":{"id":15368}}]"#,
        )
        .unwrap();
        let runs = runs.as_array().unwrap();
        assert_eq!(Failed::new("t", runs.iter()).job, Some(9));
        assert_eq!(Failed::new("t", runs[2..].iter()).job, None);
    }
}
