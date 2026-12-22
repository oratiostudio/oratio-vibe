//! A Unix domain socket in a folder only the owner can enter, with the other end's user checked.

use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

const SOCKET: &str = "sock";

fn denied(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why.to_string())
}

fn me() -> u32 {
    // Cannot fail and has no preconditions.
    unsafe { libc::geteuid() }
}

/// Owned by this user, with no access for anyone else.
pub(crate) fn private(meta: &fs::Metadata) -> bool {
    meta.uid() == me() && meta.mode() & 0o077 == 0
}

/// Makes the folder, or narrows the one that is there, if it is a real folder of ours.
pub(crate) fn prepare_dir(dir: &Path) -> io::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != me() {
        return Err(denied("the control folder is not a folder of this user"));
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

pub(crate) fn check_dir(dir: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if meta.is_dir() && private(&meta) {
        Ok(())
    } else {
        Err(denied("the control folder is open to other users"))
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_user(s: &UnixStream) -> io::Result<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // `cred` and `len` are valid for writes and `len` holds the size of `cred`.
    let r = unsafe {
        libc::getsockopt(
            s.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    if r == 0 {
        Ok(cred.uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn peer_user(s: &UnixStream) -> io::Result<u32> {
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    // Both pointers are valid for writes.
    if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A connection that fails once its time is up, however slowly the other end sends.
pub(crate) struct Stream {
    socket: UnixStream,
    until: Instant,
}

impl Stream {
    fn new(socket: UnixStream, time: Duration) -> io::Result<Stream> {
        if peer_user(&socket)? != me() {
            return Err(denied("the other end is another user"));
        }
        Ok(Stream {
            socket,
            until: Instant::now() + time,
        })
    }

    fn left(&self) -> io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(left)
        }
    }
}

/// macOS refuses a time limit once the other end has closed. Nothing can block then: what is left is
/// read, or the write fails at once.
fn limited(set: io::Result<()>) -> io::Result<()> {
    match set {
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => Ok(()),
        other => other,
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        limited(self.socket.set_read_timeout(Some(self.left()?)))?;
        self.socket.read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        limited(self.socket.set_write_timeout(Some(self.left()?)))?;
        self.socket.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) struct Listener {
    socket: UnixListener,
    path: std::path::PathBuf,
}

impl Listener {
    /// The caller holds the single-instance lock, so a socket already there was left behind.
    pub(crate) fn bind(_data_dir: &Path, control: &Path) -> io::Result<Listener> {
        let path = control.join(SOCKET);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_socket() => fs::remove_file(&path)?,
            Ok(_) => return Err(denied("something that is not a socket is in the way")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let socket = UnixListener::bind(&path).map_err(|e| {
            // The system's limit is about 100 bytes.
            if e.kind() == io::ErrorKind::InvalidInput {
                io::Error::new(
                    e.kind(),
                    "the path of the app data folder is too long for a socket",
                )
            } else {
                e
            }
        })?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Listener { socket, path })
    }

    pub(crate) fn accept(&self, time: Duration) -> io::Result<Stream> {
        Stream::new(self.socket.accept()?.0, time)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(crate) fn connect(_data_dir: &Path, control: &Path, time: Duration) -> io::Result<Stream> {
    Stream::new(UnixStream::connect(control.join(SOCKET))?, time)
}
