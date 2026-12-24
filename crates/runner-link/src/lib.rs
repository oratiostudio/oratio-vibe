//! The local link between the app and the lead runner (`docs/specs/lead-runner.md`, sections 4.8 and
//! 7.2): a Unix domain socket, or a named pipe on Windows. It opens no network port.
//!
//! - **Same user only.** The socket is in a folder of mode 0700 and the kernel's record of the other end's
//!   user is checked on both sides; the pipe's access list names the current user and refuses remote
//!   clients.
//! - **A secret per start.** The server writes it to a file only its owner can read. Both ends prove they
//!   hold it before a request or an answer is used; it is never sent. `project-runner serve` runs until it is
//!   killed, so the secret (and the Unix socket) stay behind: nothing answers them, a client reports that the
//!   runner is not running, and the next start replaces both.
//! - **Bounded.** Sizes, the time one exchange may take and the number of open connections are capped.
//!
//! Everything sits in `control/` under the app's data folder, so an agent's sandbox can be denied that
//! folder without denying the job clones beside it. A program that runs as the same user and is not
//! sandboxed can read the secret: this link does not contain such a program.

mod auth;
pub mod protocol;
#[cfg(unix)]
#[path = "unix.rs"]
mod sys;
#[cfg(windows)]
#[path = "windows.rs"]
mod sys;

use auth::{Speaker, BYTES};
pub use protocol::{
    AuditRecord, Candidate, Feed, JobSummary, Limits, LiveJob, Refusal, Reply, Request, Step,
    Tokens, Used, MAX_REPLY, MAX_REQUEST,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// How long one whole exchange may take. A handler has to answer well within it.
const TIME: Duration = Duration::from_secs(5);
/// Connections served at once. Further ones are closed.
const MAX_CONNECTIONS: usize = 8;
const VERSION: u32 = 1;
/// The longest handshake message.
const SMALL: usize = 512;
/// A message that carries another as a JSON string can be twice its length.
const fn wrapped(body: usize) -> usize {
    2 * body + SMALL
}

pub fn control_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("control")
}

/// Makes the control folder, closed to other users, or narrows the one that is there. For a caller that
/// needs it to exist before [`Server::bind`] has made it: one made with the default mode would be reported
/// as [`Error::Untrusted`] instead of [`Error::NotRunning`].
pub fn prepare_control_dir(data_dir: &Path) -> io::Result<()> {
    sys::prepare_dir(&control_dir(data_dir))
}

fn secret_file(data_dir: &Path) -> PathBuf {
    control_dir(data_dir).join("secret")
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: u32,
    nonce: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Challenge {
    nonce: String,
    proof: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    proof: String,
    body: String,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// A message is its length in four little-endian bytes, then that many bytes of JSON.
fn send(w: &mut impl Write, message: &impl Serialize, max: usize) -> io::Result<()> {
    let body = serde_json::to_vec(message).map_err(|_| invalid())?;
    if body.len() > max {
        return Err(invalid());
    }
    let mut frame = (body.len() as u32).to_le_bytes().to_vec();
    frame.extend(body);
    w.write_all(&frame)
}

fn receive<T: serde::de::DeserializeOwned>(r: &mut impl Read, max: usize) -> io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    // Checked before anything is set aside for it.
    if len > max {
        return Err(invalid());
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    if !protocol::is_object(&body) {
        return Err(invalid());
    }
    serde_json::from_slice(&body).map_err(|_| invalid())
}

/// The server's side of one exchange. Nothing is handled unless the client proves it holds the secret.
fn answer(
    stream: &mut (impl Read + Write),
    secret: &[u8; BYTES],
    handle: &dyn Fn(Request) -> Reply,
) -> io::Result<()> {
    let hello: Hello = receive(stream, SMALL)?;
    let theirs = auth::unhex(&hello.nonce).ok_or_else(invalid)?;
    if hello.version != VERSION {
        return Err(invalid());
    }
    let ours = auth::random()?;
    let challenge = Challenge {
        nonce: auth::hex(&ours),
        proof: auth::hex(&auth::proof(secret, Speaker::Server, &theirs, &ours, "")),
    };
    send(stream, &challenge, SMALL)?;
    let request: Signed = receive(stream, wrapped(MAX_REQUEST))?;
    let expected = auth::proof(secret, Speaker::Client, &theirs, &ours, &request.body);
    if !auth::unhex(&request.proof).is_some_and(|p| auth::same(&p, &expected)) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let reply = match Request::parse(&request.body) {
        Some(r) => handle(r),
        None => Reply::Refused {
            reason: Refusal::Invalid,
        },
    };
    let mut body = serde_json::to_string(&reply).map_err(|_| invalid())?;
    if body.len() > MAX_REPLY {
        body = serde_json::to_string(&Reply::Refused {
            reason: Refusal::Unavailable,
        })
        .map_err(|_| invalid())?;
    }
    let proof = auth::hex(&auth::proof(secret, Speaker::Answer, &theirs, &ours, &body));
    send(stream, &Signed { proof, body }, wrapped(MAX_REPLY))
}

/// The client's side of one exchange. The request is sent only to a server that proved it holds the secret.
fn ask(stream: &mut (impl Read + Write), secret: &[u8; BYTES], body: String) -> io::Result<Reply> {
    let ours = auth::random()?;
    let hello = Hello {
        version: VERSION,
        nonce: auth::hex(&ours),
    };
    send(stream, &hello, SMALL)?;
    let challenge: Challenge = receive(stream, SMALL)?;
    let theirs = auth::unhex(&challenge.nonce).ok_or_else(invalid)?;
    let check = |proof: &str, who, body: &str| {
        let expected = auth::proof(secret, who, &ours, &theirs, body);
        auth::unhex(proof)
            .is_some_and(|p| auth::same(&p, &expected))
            .then_some(())
            .ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))
    };
    check(&challenge.proof, Speaker::Server, "")?;
    let proof = auth::hex(&auth::proof(secret, Speaker::Client, &ours, &theirs, &body));
    send(stream, &Signed { proof, body }, wrapped(MAX_REQUEST))?;
    let reply: Signed = receive(stream, wrapped(MAX_REPLY))?;
    check(&reply.proof, Speaker::Answer, &reply.body)?;
    serde_json::from_str(&reply.body).map_err(|_| invalid())
}

/// The listening end. Dropping it removes the secret and the socket; a killed process drops nothing.
pub struct Server {
    listener: sys::Listener,
    secret: [u8; BYTES],
    secret_file: PathBuf,
    /// Held while the server lives, so there is one per data folder.
    _lock: fs::File,
}

impl Server {
    /// Takes the data folder's one server place and writes a new secret. The caller checks that the
    /// runner is turned on.
    pub fn bind(data_dir: &Path) -> io::Result<Server> {
        let control = control_dir(data_dir);
        sys::prepare_dir(&control)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(control.join("lock"))?;
        lock.try_lock().map_err(|_| {
            io::Error::new(
                io::ErrorKind::AddrInUse,
                "another runner is already listening",
            )
        })?;
        let secret_file = secret_file(data_dir);
        // Written before the socket opens, so a client never finds the one without the other.
        let secret = auth::write_secret(&secret_file)?;
        let listener = sys::Listener::bind(data_dir, &control)?;
        Ok(Server {
            listener,
            secret,
            secret_file,
            _lock: lock,
        })
    }

    /// Answers requests until the process ends.
    pub fn serve(self, handle: impl Fn(Request) -> Reply + Send + Sync + 'static) -> ! {
        let handle = Arc::new(handle);
        let open = Arc::new(AtomicUsize::new(0));
        loop {
            let mut stream = match self.listener.accept(TIME) {
                Ok(s) => s,
                Err(_) => {
                    // Another user, a client that left, or no handles to spare: wait, so it cannot spin.
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
            };
            if open.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                continue;
            }
            open.fetch_add(1, Ordering::SeqCst);
            let (handle, open, secret) = (handle.clone(), Slot(open.clone()), self.secret);
            // On failure the closure is dropped, which gives the place back.
            let _ = std::thread::Builder::new().spawn(move || {
                let _open = open;
                let _ = answer(&mut stream, &secret, &*handle);
            });
        }
    }
}

struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.secret_file);
    }
}

#[derive(Debug)]
pub enum Error {
    /// Nothing is listening for this data folder.
    NotRunning,
    /// The other end, or a file of the link, is not what it should be.
    Untrusted,
    /// The request is longer than [`MAX_REQUEST`].
    TooLong,
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotRunning => f.write_str("the runner is not running"),
            Error::Untrusted => f.write_str("the runner's socket cannot be trusted"),
            Error::TooLong => f.write_str("the request is too long"),
            Error::Io(e) => write!(f, "the runner did not answer: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        use io::ErrorKind as K;
        match e.kind() {
            K::NotFound | K::ConnectionRefused => Error::NotRunning,
            K::PermissionDenied => Error::Untrusted,
            _ => Error::Io(e),
        }
    }
}

/// Sends one request to the runner of this data folder and returns its answer.
pub fn request(data_dir: &Path, request: &Request) -> Result<Reply, Error> {
    let body = serde_json::to_string(request).map_err(|_| Error::TooLong)?;
    if body.len() > MAX_REQUEST {
        return Err(Error::TooLong);
    }
    let data_dir = data_dir.to_path_buf();
    // The stream's own limit does not cover everything: a Linux socket's connect waits while the queue of
    // a stopped runner is full, and a pipe's write waits while another program that holds the name does
    // not read.
    within(TIME + Duration::from_secs(1), move || {
        let control = control_dir(&data_dir);
        sys::check_dir(&control)?;
        let secret = auth::read_secret(&secret_file(&data_dir))?;
        let mut stream = sys::connect(&data_dir, &control, TIME)?;
        Ok(ask(&mut stream, &secret, body)?)
    })
}

/// Runs `work` on its own thread and stops waiting for it after `time`. A thread that is stuck stays behind.
fn within<T: Send + 'static>(
    time: Duration,
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let (done, result) = std::sync::mpsc::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = done.send(work());
    })?;
    result
        .recv_timeout(time)
        .unwrap_or_else(|_| Err(Error::Io(io::ErrorKind::TimedOut.into())))
}

#[cfg(test)]
mod tests;
