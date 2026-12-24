//! One running copy per user session: the replacement for `app.requestSingleInstanceLock()` and
//! the `second-instance` event (`src/main.ts:1011-1017`), where a second launch quit and the
//! first instance opened its workspace.
//!
//! Windows uses a named mutex `Local\{name}` as the lock and a named auto-reset event
//! `Local\{name}.signal` for "open your workspace". Signals coalesce: several launches between two
//! polls count once. macOS holds an advisory file lock and receives Unix-domain datagrams in a
//! private per-user directory; both are automatically released when the process exits.

use std::fmt;
use std::time::Duration;

/// The lock held by the first instance. Dropping it releases the lock.
pub struct Instance {
    #[cfg(any(windows, target_os = "macos"))]
    handles: Option<imp::Handles>,
    error: Option<String>,
}

/// Returned to a second instance; [`AlreadyRunning::signal`] asks the first one to show itself.
pub struct AlreadyRunning {
    name: String,
    #[cfg(any(windows, target_os = "macos"))]
    event: imp::Handle,
}

/// Take the single-instance lock `name` (use [`crate::APP_NAME`]).
///
/// If the OS lock cannot be created at all, this returns an
/// `Instance` that does not enforce anything; [`Instance::error`] says why.
pub fn acquire(name: &str) -> Result<Instance, AlreadyRunning> {
    imp::acquire(name)
}

/// The kernel object name for `name` with a suffix: `Local\` (per session) and no backslashes.
pub fn object_name(name: &str, suffix: &str) -> String {
    format!("Local\\{}{suffix}", name.replace('\\', "_"))
}

impl Instance {
    /// Whether another launch asked us to open the workspace since the last call (`second-instance`).
    pub fn poll_signals(&self) -> bool {
        self.wait_signal(Duration::ZERO)
    }

    /// Wait up to `timeout` for a signal (for a background thread that forwards signals to the UI).
    pub fn wait_signal(&self, _timeout: Duration) -> bool {
        #[cfg(windows)]
        if let Some(handles) = &self.handles {
            return imp::wait(&handles.event, _timeout);
        }
        #[cfg(target_os = "macos")]
        if let Some(handles) = &self.handles {
            return imp::wait(handles, _timeout);
        }
        false
    }

    /// Why the lock is not enforced, if it is not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl AlreadyRunning {
    /// Ask the first instance to open its workspace.
    pub fn signal(&self) -> Result<(), String> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            imp::set(&self.event)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Err(crate::not_supported("Single-instance signalling"))
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Debug for AlreadyRunning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlreadyRunning").field("name", &self.name).finish()
    }
}

impl fmt::Display for AlreadyRunning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is already running.", self.name)
    }
}

impl std::error::Error for AlreadyRunning {}

impl fmt::Debug for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Instance").field("error", &self.error).finish()
    }
}

#[cfg(windows)]
mod imp {
    use super::{AlreadyRunning, Instance, object_name};
    use crate::win::{last_error, pcwstr, wide};
    use std::time::Duration;
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject};

    pub struct Handle(HANDLE);
    // Kernel object handles may be used from any thread.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}
    impl Drop for Handle {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Handles {
        _mutex: Handle,
        pub event: Handle,
    }

    pub fn acquire(name: &str) -> Result<Instance, AlreadyRunning> {
        let unenforced = |error: String| Instance { handles: None, error: Some(error) };
        let event_name = wide(&object_name(name, ".signal"));
        // Auto-reset, initially unsignalled; opened if the first instance already created it.
        let event = match unsafe { CreateEventW(None, false, false, pcwstr(&event_name)) } {
            Ok(handle) => Handle(handle),
            Err(e) => return Ok(unenforced(format!("Could not create the single-instance signal: {}", e.message()))),
        };
        let mutex_name = wide(&object_name(name, ""));
        let mutex = unsafe { CreateMutexW(None, false, pcwstr(&mutex_name)) };
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = match mutex {
            Ok(handle) => Handle(handle),
            Err(_) => return Ok(unenforced(last_error("CreateMutexW"))),
        };
        if already {
            drop(mutex);
            return Err(AlreadyRunning { name: name.to_string(), event });
        }
        Ok(Instance { handles: Some(Handles { _mutex: mutex, event }), error: None })
    }

    pub fn wait(event: &Handle, timeout: Duration) -> bool {
        let millis = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        (unsafe { WaitForSingleObject(event.0, millis) }) == WAIT_OBJECT_0
    }

    pub fn set(event: &Handle) -> Result<(), String> {
        unsafe { SetEvent(event.0) }.map_err(|e| format!("Could not reach the running instance: {}", e.message()))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{AlreadyRunning, Instance};
    use std::fs::{self, DirBuilder, File, OpenOptions};
    use std::io::{self, ErrorKind};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::os::unix::net::UnixDatagram;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    pub struct Handle(PathBuf);

    pub struct Handles {
        _lock: File,
        socket: UnixDatagram,
        pub event: Handle,
    }

    impl Drop for Handles {
        fn drop(&mut self) {
            // The socket must be removed before releasing the lock; a new owner can then bind it.
            let _ = fs::remove_file(&self.event.0);
            // Release explicitly in case a concurrently forked child still holds the file
            // descriptor briefly before exec closes it.
            unsafe { libc::flock(self._lock.as_raw_fd(), libc::LOCK_UN); }
        }
    }

    fn acquire_paths(name: &str) -> io::Result<(PathBuf, PathBuf)> {
        let uid = unsafe { libc::geteuid() };
        // A short, stable path also lets command-line and app-bundle launches rendezvous even
        // when their TMPDIR environments differ. Unix-domain socket paths have a 104-byte limit.
        let directory = PathBuf::from(format!("/private/tmp/meeting-copilot-{uid}"));
        match DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
        let metadata = fs::symlink_metadata(&directory)?;
        if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(ErrorKind::PermissionDenied, "The instance directory is not private."));
        }
        // Stable FNV-1a, so different builds of the same app also use the same lock.
        let hash = name.bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3));
        let stem = format!("{hash:016x}");
        Ok((directory.join(format!("{stem}.lock")), directory.join(format!("{stem}.sock"))))
    }

    pub fn acquire(name: &str) -> Result<Instance, AlreadyRunning> {
        let unenforced = |error: io::Error| Instance {
            handles: None,
            error: Some(format!("Could not create the single-instance lock: {error}")),
        };
        let (lock_path, socket_path) = match acquire_paths(name) {
            Ok(paths) => paths,
            Err(e) => return Ok(unenforced(e)),
        };
        let lock = match OpenOptions::new().create(true).read(true).write(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW).open(lock_path) {
            Ok(lock) => lock,
            Err(e) => return Ok(unenforced(e)),
        };
        loop {
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                break;
            }
            let error = io::Error::last_os_error();
            match error.kind() {
                ErrorKind::Interrupted => continue,
                ErrorKind::WouldBlock => return Err(AlreadyRunning { name: name.to_owned(), event: Handle(socket_path) }),
                _ => return Ok(unenforced(error)),
            }
        }
        // A crash may leave the pathname behind. With the lock held it is safe to clear it.
        match fs::remove_file(&socket_path) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Ok(unenforced(e)),
        }
        let socket = match UnixDatagram::bind(&socket_path).and_then(|socket| {
            socket.set_nonblocking(true)?;
            Ok(socket)
        }) {
            Ok(socket) => socket,
            Err(e) => return Ok(unenforced(e)),
        };
        Ok(Instance { handles: Some(Handles { _lock: lock, socket, event: Handle(socket_path) }), error: None })
    }

    pub fn wait(handles: &Handles, timeout: Duration) -> bool {
        let started = Instant::now();
        let mut fd = libc::pollfd { fd: handles.socket.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        loop {
            let millis = timeout.saturating_sub(started.elapsed()).as_millis().min(i32::MAX as u128) as i32;
            let ready = unsafe { libc::poll(&mut fd, 1, millis) };
            if ready == 0 { return false; }
            if ready > 0 { break; }
            if io::Error::last_os_error().kind() != ErrorKind::Interrupted || started.elapsed() >= timeout {
                return false;
            }
        }
        let mut received = false;
        let mut buffer = [0];
        loop {
            match handles.socket.recv(&mut buffer) {
                Ok(_) => received = true,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return received,
            }
        }
    }

    pub fn set(event: &Handle) -> Result<(), String> {
        let unavailable = |e: io::Error| format!("Could not reach the running instance: {e}");
        let socket = UnixDatagram::unbound().map_err(unavailable)?;
        socket.set_nonblocking(true).map_err(unavailable)?;
        let started = Instant::now();
        loop {
            match socket.send_to(&[1], &event.0) {
                Ok(_) => return Ok(()),
                // The lock owner may still be initializing its socket; briefly retry.
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused | ErrorKind::Interrupted)
                    && started.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(10)),
                // A full datagram queue already contains a raise request.
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.raw_os_error() == Some(libc::ENOBUFS) => return Ok(()),
                Err(e) => return Err(unavailable(e)),
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::{AlreadyRunning, Instance};

    pub fn acquire(_name: &str) -> Result<Instance, AlreadyRunning> {
        Ok(Instance { error: Some(crate::not_supported("The single-instance lock")) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_names_are_session_local() {
        assert_eq!(object_name("Meeting Copilot", ""), "Local\\Meeting Copilot");
        assert_eq!(object_name("a\\b", ".signal"), "Local\\a_b.signal");
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn second_acquire_signals_the_first() {
        let name = format!("commit-bird-platform-test-{}", std::process::id());
        let first = acquire(&name).expect("first acquire");
        assert!(first.error().is_none());
        assert!(!first.poll_signals());
        let second = acquire(&name).expect_err("second acquire must fail");
        assert_eq!(second.to_string(), format!("{name} is already running."));
        second.signal().unwrap();
        second.signal().unwrap();
        assert!(first.poll_signals());
        assert!(!first.poll_signals(), "signals coalesce");
        drop(second);
        drop(first);
        let again = acquire(&name).expect("lock is released on drop");
        drop(again);
    }
}
