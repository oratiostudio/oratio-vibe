//! The lead runner: settings, job state machine, SQLite store, run lock and audit log, and each job's
//! worktree and the merge loop (`docs/specs/lead-runner.md`, phases C1, C3 and C4).
//!
//! **Nothing here launches an agent on its own, and the `project-runner` binary launches none and writes to
//! no repository.** Its only network use is `gh` GET queries in the check before a job ([`preflight`], phase
//! C6). Library writes go to the runner's own database in the app's data folder, to the OS keychain when the
//! owner stores the token, to the runner's own clones and job worktrees in that folder ([`worktree`], which
//! also runs git over the network) and, from [`merge_loop`], two writes to GitHub: the push of a job's
//! `queue/` branch and the opening of its pull request ([`publish`]). Nothing merges. `serve` also keeps its
//! socket, secret and lock in that folder, and answers the app over that socket ([`control`], phase D1). All
//! of it happens only when the owner has turned the runner on in its settings file. A missing or malformed
//! settings file means off. [`adapter`] starts an agent process when [`merge_loop`] calls it; the binary
//! calls neither.

pub mod adapter;
pub mod control;
pub mod credentials;
pub mod github;
pub mod merge_loop;
pub mod preflight;
pub mod publish;
pub mod settings;
pub mod state;
pub mod store;
pub mod workflows;
pub mod worktree;
