//! `project-runner`: looks at the runner's state, stores the owner's token, checks a repository, takes the
//! owner's approval of an item and answers the app over a local socket. It launches nothing, and nothing here turns the runner on: the owner does that by writing `runner.json`
//! in the app's data folder.

use project_runner::approve;
use project_runner::control;
use project_runner::credentials::{read_token, CredentialStore, Keychain};
use project_runner::github::Gh;
use project_runner::preflight;
use project_runner::settings::{self, Off};
use project_runner::stop;
use project_runner::store::{database_file, is_unsafe_to_show, Store};
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str =
    "usage: project-runner <status|jobs|export|serve|stop|resume|check owner/name|approve owner/name [item] [--file ROADMAP.md]|token set|token status|token delete>
`approve` lists the unfinished items on the default branch; with an item it shows it and asks you to confirm.
`stop` halts every job and starts none until `resume`.
`token set` reads the token from standard input, never from an argument.";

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
        ["token", action @ ("set" | "status" | "delete")] => return token(action),
        ["check", repository] => return check(repository),
        ["approve", rest @ ..] => return approve_item(rest),
        ["serve"] => return serve(),
        ["export"] => return export(),
        [action @ ("stop" | "resume")] => return global_stop(action),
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

fn fail(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}

/// Works whether the runner is on or off.
fn global_stop(action: &str) -> ExitCode {
    let Some(dir) = project_core::exposure::data_dir() else {
        return fail("There is no app data folder.");
    };
    // Written down as for the app's buttons, when the runner is on and its database can be written.
    let record = |line| {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let _ = Store::open(&dir).and_then(|mut s| s.record_owner_action(line, None, now));
    };
    let done = if action == "stop" {
        // Only a stop that took effect is written down.
        stop::stop(&dir).map(|()| {
            record("stop all");
            "Stopped. No job starts until `project-runner resume`."
        })
    } else {
        record("resume all");
        stop::resume(&dir).map(|()| "The global stop is off.")
    };
    match done {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(format!("The global stop could not be changed: {e}")),
    }
}

fn token(action: &str) -> ExitCode {
    let keychain = Keychain;
    let result = match action {
        "set" => {
            let input = std::io::stdin();
            // A terminal would show the token on screen as it is typed or pasted.
            if input.is_terminal() {
                return fail(
                    "Pipe the token in, for example from a password manager's command line tool \
                     into `project-runner token set`.",
                );
            }
            let token = match read_token(input.lock()) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            keychain
                .set(&token)
                .map(|()| "The token is stored in the OS keychain.")
        }
        "status" => keychain.get().map(|t| match t {
            Some(_) => "A token is stored.",
            None => "No token is stored.",
        }),
        _ => keychain.delete().map(|deleted| {
            if deleted {
                "The token was deleted."
            } else {
                "No token was stored."
            }
        }),
    };
    match result {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn check(repository: &str) -> ExitCode {
    let Some(dir) = project_core::exposure::data_dir() else {
        return fail("The runner is off: there is no app data folder.");
    };
    let enabled = match settings::load(&dir) {
        Ok(e) => e,
        Err(why) => return fail(format!("The runner is off: {why}.")),
    };
    match preflight::check(&enabled, repository, &Keychain, Gh::find) {
        Ok(clearance) => {
            println!("A job may start in {}.", clearance.repository());
            println!(
                "Required checks: {}",
                shown(&clearance.required_checks().join(", "))
            );
            if clearance.review_gaps().is_empty() {
                println!("The review path is confirmed.");
            } else {
                println!("Auto-merge must stay off:");
                for gap in clearance.review_gaps() {
                    println!("  {gap}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(refusal) => fail(format!("No job may start: {refusal}.")),
    }
}

fn approve_item(args: &[&str]) -> ExitCode {
    let Some(dir) = project_core::exposure::data_dir() else {
        return fail("The runner is off: there is no app data folder.");
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let input = std::io::stdin();
    let interactive = input.is_terminal() && std::io::stdout().is_terminal();
    let done = approve::command(
        &dir,
        args,
        interactive,
        &mut input.lock(),
        &mut std::io::stdout(),
        &Keychain,
        Gh::find,
        now,
    );
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

fn serve() -> ExitCode {
    let Some(dir) = project_core::exposure::data_dir() else {
        return fail("The runner is off: there is no app data folder.");
    };
    match control::bind(&dir) {
        Ok(server) => {
            println!("Listening for the app. Stop with Ctrl-C.");
            server.serve(move |request| control::handle(&dir, request))
        }
        Err(e) => fail(e),
    }
}

/// Rewrites the ledger files the app reads. They are also written after every change.
fn export() -> ExitCode {
    let Some(dir) = project_core::exposure::data_dir() else {
        return fail("The runner is off: there is no app data folder.");
    };
    let written = Store::open(&dir).and_then(|s| project_runner::ledger_export::write(&s, &dir));
    match written {
        Ok(files) if files.is_empty() => println!("No jobs."),
        Ok(files) => {
            for f in files {
                println!("{}", f.display());
            }
        }
        Err(e) => return fail(e),
    }
    ExitCode::SUCCESS
}

/// The database can be edited by hand, so nothing from it reaches the terminal able to steer it.
fn shown(s: &str) -> String {
    s.replace(is_unsafe_to_show, "?")
}

fn run(dir: &Path, list: bool) -> Result<(), project_runner::store::Error> {
    if !list && stop::is_stopped(dir) {
        println!("The global stop is on: no job starts until `project-runner resume`.");
    }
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
    let (jobs, running, pauses) = match Store::open_read_only(dir)? {
        Some(store) => (store.jobs()?, store.running()?, store.pauses()?),
        None => (Vec::new(), 0, Vec::new()),
    };
    if list {
        for j in &jobs {
            let pr = j.pr.map(|p| format!(" #{}", p.number)).unwrap_or_default();
            println!(
                "{}\t{}\t{}\t{}{pr}",
                j.id,
                j.state.code(),
                shown(&j.repository),
                shown(&j.item_id)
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
        println!("Jobs: {} ({running} running)", jobs.len());
        for (repository, reason) in pauses {
            println!("Paused: {}: {}", shown(&repository), shown(&reason));
        }
        for repository in enabled.repositories() {
            if stop::is_paused(dir, repository) {
                println!("Paused by you: {repository}");
            }
        }
    }
    Ok(())
}
