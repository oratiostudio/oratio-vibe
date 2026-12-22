//! A named pipe that only the current user may open and that refuses other machines. The secret file and
//! the two-way proof guard against another program that took the pipe's name first.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Room for the largest frame, a whole answer and its length, so writing one does not wait for the reader.
const BUFFER: u32 = crate::wrapped(crate::protocol::MAX_REPLY) as u32 + 4;

/// The pipe's name follows from the data folder, so both ends find it without telling each other.
fn name(data_dir: &Path) -> String {
    let mut h = Sha256::new();
    h.update(data_dir.to_string_lossy().to_lowercase().as_bytes());
    let id = crate::auth::hex(&h.finalize()[..16]);
    format!(r"\\.\pipe\project-explorer-runner-{id}")
}

pub(crate) fn prepare_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    check_dir(dir)
}

/// The app data folder is in the user's profile, which other users cannot enter.
pub(crate) fn check_dir(dir: &Path) -> io::Result<()> {
    if fs::symlink_metadata(dir)?.is_dir() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the control folder is not a folder",
        ))
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The current user's security id in its text form.
fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = std::ptr::null_mut();
    // The pseudo handle of this process is always valid.
    check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // Aligned for `TOKEN_USER`, and larger than it can be.
    let mut buf = [0u64; 64];
    let mut len = 0;
    let read = check(unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut len,
        )
    });
    unsafe { CloseHandle(token) };
    read?;
    // Filled with a `TOKEN_USER` by the call above.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    let mut text = std::ptr::null_mut();
    check(unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) })?;
    // A NUL-terminated string that the call allocated.
    let sid = unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        sid
    };
    Ok(sid)
}

/// One instance of the pipe, open to the current user and nobody else.
fn instance(name: &str, first: bool) -> io::Result<OwnedHandle> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let sddl = wide(&format!("D:P(A;;GA;;;{})", user_sid()?));
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    })?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let open = PIPE_ACCESS_DUPLEX
        | if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
    let name = wide(name);
    // The name is NUL-terminated and the attributes outlive the call.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    let made = if handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // A new handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    };
    unsafe { LocalFree(descriptor) };
    made
}

/// A connection whose reads fail once its time is up. Writes fit in the pipe's buffer.
pub(crate) struct Stream {
    pipe: fs::File,
    until: Instant,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = 0;
            // Only the count of waiting bytes is asked for.
            check(unsafe {
                PeekNamedPipe(
                    self.pipe.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut ready,
                    std::ptr::null_mut(),
                )
            })?;
            if ready > 0 {
                return self.pipe.read(buf);
            }
            if Instant::now() >= self.until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pipe.write(buf)
    }

    // Flushing a pipe waits for the other end to read, without a limit.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) struct Listener {
    name: String,
    /// The instance the next client connects to. One always exists, so the name stays ours.
    waiting: Mutex<Option<OwnedHandle>>,
}

impl Listener {
    /// Fails if any other process already serves this name.
    pub(crate) fn bind(data_dir: &Path, _control: &Path) -> io::Result<Listener> {
        let name = name(data_dir);
        let first = instance(&name, true)?;
        Ok(Listener {
            name,
            waiting: Mutex::new(Some(first)),
        })
    }

    pub(crate) fn accept(&self, time: Duration) -> io::Result<Stream> {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let pipe = match waiting.take() {
            Some(p) => p,
            None => instance(&self.name, false)?,
        };
        // A pipe handle opened without overlapped input and output.
        let connected =
            check(unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) });
        *waiting = instance(&self.name, false).ok();
        match connected {
            Err(e) if e.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) => Err(e),
            _ => Ok(Stream {
                pipe: fs::File::from(pipe),
                until: Instant::now() + time,
            }),
        }
    }
}

pub(crate) fn connect(data_dir: &Path, _control: &Path, time: Duration) -> io::Result<Stream> {
    let name = name(data_dir);
    let until = Instant::now() + time;
    loop {
        let opened = fs::OpenOptions::new()
            .read(true)
            .write(true)
            // Whoever serves the pipe may learn who we are, never act as us.
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&name);
        match opened {
            Ok(pipe) => return Ok(Stream { pipe, until }),
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes on a pipe have no time limit, so the largest frame must not wait for a reader.
    #[test]
    fn the_largest_answer_is_written_without_a_reader() {
        let d = tempfile::tempdir().unwrap();
        let listener = Listener::bind(d.path(), d.path()).unwrap();
        let _client = connect(d.path(), d.path(), Duration::from_secs(5)).unwrap();
        let mut server = listener.accept(Duration::from_secs(5)).unwrap();
        let (done, written) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let frame = vec![0; crate::wrapped(crate::protocol::MAX_REPLY) + 4];
            done.send(server.write_all(&frame)).unwrap();
        });
        written
            .recv_timeout(Duration::from_secs(5))
            .expect("the write waited for a reader")
            .unwrap();
    }
}
