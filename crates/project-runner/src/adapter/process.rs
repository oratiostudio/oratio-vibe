//! Ends a whole process tree. On Unix the child leads its own process group and its descendants are
//! listed with `ps`, so a command that started a group of its own is found too. On Windows the child
//! is put in a job object that kills everything in it.
//!
//! Limit: on Unix a process that left the group and whose parents have already exited is not found.

use std::process::{Child, Command};

pub use os::Tree;

/// Makes the command able to be killed as a tree. Call before `spawn`.
pub fn prepare(command: &mut Command) {
    os::prepare(command)
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::collections::BTreeSet;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::Stdio;

    pub fn prepare(command: &mut Command) {
        command.process_group(0);
    }

    /// Adds who descends from `root`, given `(pid, parent)` pairs. A root of 0 or 1 is no child of
    /// ours: the kernel's own processes and every orphan hang off those.
    fn descendants(root: i32, pairs: &[(i32, i32)], seen: &mut BTreeSet<i32>) {
        if root <= 1 {
            return;
        }
        let mut parents = vec![root];
        while let Some(parent) = parents.pop() {
            for &(pid, ppid) in pairs {
                if ppid == parent && pid > 1 && seen.insert(pid) {
                    parents.push(pid);
                }
            }
        }
    }

    pub struct Tree {
        root: i32,
        seen: BTreeSet<i32>,
        reaped: bool,
    }

    impl Tree {
        pub fn of(child: &Child) -> std::io::Result<Tree> {
            Ok(Tree {
                root: child.id() as i32,
                seen: BTreeSet::new(),
                reaped: false,
            })
        }

        /// Remembers who descends from the child while the links to it still exist.
        pub fn note(&mut self) {
            // Once the child is collected its id can be given to someone else.
            if self.reaped || self.root <= 1 {
                return;
            }
            let ps = ["/bin/ps", "/usr/bin/ps"]
                .into_iter()
                .find(|p| Path::new(p).exists())
                .unwrap_or("ps");
            let Ok(out) = Command::new(ps)
                .args(["-A", "-o", "pid=,ppid="])
                .stdin(Stdio::null())
                .output()
            else {
                return;
            };
            let pairs: Vec<(i32, i32)> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    let mut f = l.split_whitespace();
                    Some((f.next()?.parse().ok()?, f.next()?.parse().ok()?))
                })
                .collect();
            descendants(self.root, &pairs, &mut self.seen);
        }

        /// The child has exited and been collected.
        pub fn reaped(&mut self) {
            self.reaped = true;
        }

        /// Nothing is left to signal: the ids may be reused from now on.
        pub fn release(&mut self) {
            self.reaped = true;
            self.root = 0;
            self.seen.clear();
        }

        fn signal(&self, signal: i32) {
            // SAFETY: `kill` takes plain integers. The guard keeps the group id away from 0 and 1.
            unsafe {
                if self.root > 1 {
                    libc::kill(-self.root, signal);
                }
                for &pid in &self.seen {
                    libc::kill(pid, signal);
                }
            }
        }

        /// Asks the tree to end.
        pub fn terminate(&mut self) {
            self.note();
            self.signal(libc::SIGTERM);
        }

        pub fn kill(&mut self) {
            self.note();
            self.signal(libc::SIGKILL);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_released_tree_finds_nothing_to_signal() {
            // As Linux lists them: kernel threads and `docker exec` sessions have parent 0.
            let pairs = [(1, 0), (2, 0), (3, 2), (40, 0), (50, 1), (60, 7), (61, 60)];
            let mut seen = BTreeSet::new();
            for root in [0, 1] {
                descendants(root, &pairs, &mut seen);
                assert!(seen.is_empty(), "root {root}");
            }
            descendants(7, &pairs, &mut seen);
            assert_eq!(seen, BTreeSet::from([60, 61]));

            let mut tree = Tree {
                root: 7,
                seen,
                reaped: false,
            };
            tree.release();
            tree.note();
            assert!(tree.seen.is_empty() && tree.reaped && tree.root == 0);
        }
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub fn prepare(_command: &mut Command) {}

    pub struct Tree {
        job: HANDLE,
    }

    impl Tree {
        /// The agent gets its prompt only after this, so it has started nothing yet.
        pub fn of(child: &Child) -> std::io::Result<Tree> {
            // SAFETY: the handle is checked, owned by `Tree` and closed once; the limit structure
            // is plain data of the size passed.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                let tree = Tree { job };
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                ) == 0
                    || AssignProcessToJobObject(job, child.as_raw_handle()) == 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(tree)
            }
        }

        pub fn note(&mut self) {}

        /// A job object holds processes, not ids, so there is nothing to forget.
        pub fn reaped(&mut self) {}

        pub fn release(&mut self) {}

        /// Windows has no polite request for a process without a window: the grace period is only
        /// for an agent that is about to end on its own.
        pub fn terminate(&mut self) {}

        pub fn kill(&mut self) {
            // SAFETY: the handle is open until `drop`.
            unsafe {
                TerminateJobObject(self.job, 1);
            }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            // SAFETY: opened in `of`, closed only here.
            unsafe {
                CloseHandle(self.job);
            }
        }
    }
}
