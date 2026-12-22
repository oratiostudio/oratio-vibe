//! The lead runner: settings, job state machine, SQLite store, run lock and audit log, and each job's
//! worktree (`docs/specs/lead-runner.md`, phases C1 and C3).
//!
//! **Nothing here launches an agent on its own, and the `project-runner` binary launches none and writes to
//! no repository.** Its only network use is `gh` GET queries in the check before a job ([`preflight`], phase
//! C6). Library writes go to the runner's own database in the app's data folder, to the OS keychain when the
//! owner stores the token and, only in [`worktree`] (which the binary does not call, and which also runs git
//! over the network), to the runner's own clone and job worktrees in that folder. `serve` also keeps its socket,
//! secret and lock there (the app's controls also change jobs and pause files, and start no agent), [`feed`] (which nothing calls yet) keeps each job's live telemetry beside them, and
//! [`ledger_export`] writes the ledger files the app reads. All of it happens only when
//! the owner has turned the runner on in its settings file. A missing or malformed settings file means off.
//! [`adapter`] can start an agent process when called (phase C2), through [`supervise`], which holds it
//! to the job's [`limits`] and the owner's global [`stop`] (phase C5); nothing in the binary calls it yet. `serve` answers the
//! app over a local socket ([`control`], phase D1).

pub mod adapter;
pub mod control;
pub mod credentials;
pub mod feed;
pub mod github;
pub mod ledger_export;
pub mod limits;
pub mod preflight;
pub mod settings;
pub mod state;
pub mod stop;
pub mod store;
pub mod supervise;
pub mod workflows;
pub mod worktree;
