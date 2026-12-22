//! `project-runner`: looks at the runner's state. It launches nothing, and nothing here turns the runner
//! on: the owner does that by writing `runner.json` in the app's data folder.

use project_runner::settings::{self, Off};
use project_runner::store::{database_file, Store};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: project-runner <status|jobs>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let jobs = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["status"] => false,
        ["jobs"] => true,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let Some(dir) = project_core::exposure::data_dir() else {
        println!("The runner is off: there is no app data folder.");
        return ExitCode::SUCCESS;
    };
    match run(&dir, jobs) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path, list: bool) -> Result<(), project_runner::store::Error> {
    let file = settings::settings_file(dir);
    let enabled = match settings::load(dir) {
        Ok(e) => e,
        Err(why) => {
            println!("The runner is off: {why}.");
            if why == Off::Missing {
                println!(
                    r#"To turn it on, create {} with {{"enabled": true, "repositories": ["owner/name"]}}."#,
                    file.display()
                );
            }
            return Ok(());
        }
    };
    let jobs = match Store::open_read_only(dir)? {
        Some(store) => store.jobs()?,
        None => Vec::new(),
    };
    if list {
        for j in &jobs {
            let pr = j.pr.map(|p| format!(" #{}", p.number)).unwrap_or_default();
            // The database can be edited by hand, so nothing from it reaches the terminal as a control character.
            let text = format!(
                "{}\t{}\t{}\t{}{pr}",
                j.id,
                j.state.code(),
                j.repository,
                j.item_id
            );
            println!(
                "{}",
                text.replace(|c: char| c.is_control() && c != '\t', "?")
            );
        }
        if jobs.is_empty() {
            println!("No jobs.");
        }
    } else {
        println!("The runner is on. This version launches nothing.");
        println!("Settings: {}", file.display());
        println!("Database: {}", database_file(dir).display());
        println!(
            "Repositories: {}",
            enabled.repositories().collect::<Vec<_>>().join(", ")
        );
        println!(
            "Jobs: {} ({} running)",
            jobs.len(),
            jobs.iter().filter(|j| j.state.is_running()).count()
        );
    }
    Ok(())
}
