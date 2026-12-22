//! The lead runner's state: settings, job state machine, SQLite store, run lock and audit log
//! (`docs/specs/lead-runner.md`, phase C1).
//!
//! **The `project-runner` binary launches no agent and writes to no repository.** Its only network use
//! is `gh` GET queries in the check before a job ([`preflight`], phase C6). The only writes are to the
//! runner's own database in the app's data folder, and only when the owner has turned the runner on in
//! its settings file, and to the OS keychain when the owner stores the token. A missing or malformed
//! settings file means off. [`adapter`] can start an agent process when called (phase C2); nothing
//! calls it yet.

pub mod adapter;
pub mod credentials;
pub mod github;
pub mod preflight;
pub mod settings;
pub mod state;
pub mod store;
pub mod workflows;
