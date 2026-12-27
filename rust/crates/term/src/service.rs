//! A headless owner for one PTY. The desktop may go away, even unexpectedly.
//! The owner alone parses output and answers terminal queries. Only visible cells
//! cross the connection, never a recording to replay against a live program.
//! Startup uses inherited anonymous pipes. Subsequent connections can only
//! address the original terminal, and must prove possession of its private key.

#[path = "service_client.rs"]
mod client;
#[path = "service_host.rs"]
mod host;

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{CellPoint, Exit, Key, Modifiers, Palette, Run, Size, Snapshot};

pub use client::Client;
pub use host::serve;

const FLAG: &str = "--terminal-service";
const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_FRAME: usize = 64 * 1024 * 1024;

pub fn requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == FLAG)
}

/// A layout entry cannot supply a path to a connection file. A different
/// checkout, project session or CLI cannot inherit the old terminal.
#[derive(Clone)]
pub struct Location {
    file: PathBuf,
    scope: String,
}

impl Location {
    pub fn new(profile: &Path, tab: &str, scope: String) -> io::Result<Self> {
        if !commit_bird_core::workbench::is_id(tab) {
            return Err(invalid());
        }
        Ok(Self {
            file: profile.join("terminal-services").join(tab),
            scope,
        })
    }

    pub fn shell(&self) -> Option<String> {
        self.read().ok().map(|lease| lease.shell)
    }

    pub fn exists(&self) -> bool {
        self.file.is_file()
    }

    fn read(&self) -> io::Result<Lease> {
        let file = std::fs::File::open(&self.file)?;
        let lease: Lease = serde_json::from_reader(file.take(64 * 1024))?;
        if lease.scope != self.scope {
            return Err(invalid());
        }
        Ok(lease)
    }

    fn forget(&self, key: &[u8; 32]) {
        if self.read().is_ok_and(|l| &l.key == key) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Lease {
    shell: String,
    scope: String,
    port: u16,
    key: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Bootstrap {
    key: [u8; 32],
    shell: String,
    cwd: PathBuf,
    size: Size,
    env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    run: Option<Run>,
    clean: bool,
    palette: Palette,
    location: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
enum Input {
    Write(String),
    Paste(String),
    Key(Key, Modifiers),
    Resize(u16, u16),
    Focus(bool),
    Scroll(i32),
    Bottom,
    Wheel(i32, CellPoint),
    Start(CellPoint),
    Word(CellPoint),
    Line(CellPoint),
    Extend(CellPoint),
    All,
    Clear,
    Palette(Palette),
    Processes,
    Kill,
}

#[derive(Serialize, Deserialize)]
enum Output {
    Screen(Snapshot, Option<String>),
    Title(String),
    Bell,
    Exited(Exit),
    Processes(Vec<u32>),
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid terminal connection")
}

fn send(to: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_FRAME {
        return Err(invalid());
    }
    to.write_all(&(bytes.len() as u32).to_le_bytes())?;
    to.write_all(&bytes)?;
    to.flush()
}

fn receive<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<T> {
    let mut length = [0; 4];
    from.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(invalid());
    }
    let mut bytes = vec![0; length];
    from.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn random() -> io::Result<[u8; 32]> {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| invalid())?;
    Ok(bytes)
}

// Fresh challenges in both directions. A recycled loopback port must never
// receive a typed character, a reusable credential or a terminal screen.
fn authenticate(socket: &mut TcpStream, secret: &[u8; 32], host: bool) -> io::Result<()> {
    // A later tab can be started with inherited standard handles on
    // Windows. Its helper must never keep this desktop connection alive.
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
        // SAFETY: socket owns this valid handle for the duration of the call.
        unsafe {
            SetHandleInformation(HANDLE(socket.as_raw_socket() as *mut _), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))?;
        }
    }
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let ours = random()?;
    let mut theirs = [0; 32];
    socket.write_all(&ours)?;
    socket.read_exact(&mut theirs)?;
    let proof = |role: bool| {
        let (server, client) = if host { (ours, theirs) } else { (theirs, ours) };
        [b"CommitBird:terminal:1".as_slice(), &[role as u8], &server, &client].concat()
    };
    socket.write_all(hmac::sign(&key, &proof(host)).as_ref())?;
    let mut tag = [0; 32];
    socket.read_exact(&mut tag)?;
    hmac::verify(&key, &proof(!host), &tag).map_err(|_| invalid())?;
    socket.set_read_timeout(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_require_the_same_private_key() {
        for same in [false, true] {
            let listener = std::net::TcpListener::bind((LOCAL, 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let key = random().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                authenticate(&mut socket, &key, true).is_ok()
            });
            let mut client = TcpStream::connect(address).unwrap();
            let supplied = if same { key } else { random().unwrap() };
            assert_eq!(authenticate(&mut client, &supplied, false).is_ok(), same);
            assert_eq!(server.join().unwrap(), same);
        }
    }

    #[test]
    fn oversized_message_is_rejected_before_allocation() {
        let error = receive::<Input>(&mut u32::MAX.to_le_bytes().as_slice()).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
