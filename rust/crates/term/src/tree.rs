//! Keeps a started program and everything it starts together, so that all of it can be ended
//! and none of it takes time from the meeting.

#[cfg(windows)]
pub(crate) use windows_tree::*;

/// The Unix pty creates a new login session. Interactive job control can move a program into
/// a different process group, while its session ID continues to identify the terminal it owns.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
pub(crate) struct MacSession {
    leader: u32,
    born: (u64, u64),
}

#[cfg(target_os = "macos")]
impl MacSession {
    pub(crate) fn new(leader: u32) -> Option<Self> {
        let born = Self::created(leader)?;
        Some(Self { leader, born })
    }

    fn created(pid: u32) -> Option<(u64, u64)> {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // SAFETY: libproc initializes the structure only when it returns its size.
        let read = unsafe { libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
        if read != size { return None; }
        let info = unsafe { info.assume_init() };
        Some((info.pbi_start_tvsec, info.pbi_start_tvusec))
    }

    fn leader_replaced(self) -> bool {
        Self::created(self.leader).is_some_and(|birth| birth != self.born)
    }

    pub(crate) fn ids(self) -> Vec<u32> {
        if self.leader_replaced() { return Vec::new(); }
        // SAFETY: asking for the count with a null buffer is supported by libproc.
        let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        if count <= 0 { return Vec::new(); }
        let mut pids = vec![0i32; count as usize + 128];
        let bytes = (pids.len() * std::mem::size_of::<i32>()) as i32;
        let read = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        if read <= 0 { return Vec::new(); }
        pids.truncate(read as usize);
        pids.into_iter().filter(|&pid| {
            pid > 0 && (unsafe { libc::getsid(pid) }) == self.leader as i32
                && Self::created(pid as u32).is_some_and(|birth| birth >= self.born)
        }).map(|pid| pid as u32).collect()
    }

    pub(crate) fn kill(self) {
        if self.leader_replaced() { return; }
        // Stop the leader first, then processes from any group in its session. A second pass
        // catches a child that was started just before its parent was stopped.
        for _ in 0..2 {
            let mut ids = self.ids();
            ids.sort_by_key(|&id| id != self.leader);
            for id in ids {
                // Recheck ownership immediately before signalling in case a PID was reused.
                if (unsafe { libc::getsid(id as i32) }) == self.leader as i32
                    && Self::created(id).is_some_and(|birth| birth >= self.born)
                    && !self.leader_replaced()
                {
                    unsafe { libc::kill(id as i32, libc::SIGKILL); }
                }
            }
        }
    }
}

#[cfg(windows)]
mod windows_tree {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::io::RawHandle;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PRIORITY_CLASS, JOBOBJECT_BASIC_PROCESS_ID_LIST,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows::Win32::System::Threading::{
        BELOW_NORMAL_PRIORITY_CLASS, GetProcessTimes, OpenProcess, OpenThread,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        ResumeThread, THREAD_SUSPEND_RESUME, WaitForSingleObject,
    };
    use windows::core::PCWSTR;

    /// A handle that is closed when dropped.
    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle is owned here and closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// A job object: every process in it runs below normal priority, and all of them end
    /// with [`Job::kill`] or when the job is dropped, also when this app crashes.
    pub(crate) struct Job(Owned);

    // SAFETY: a job handle may be used from any thread.
    unsafe impl Send for Job {}
    // SAFETY: the calls on it are thread safe in Windows.
    unsafe impl Sync for Job {}

    impl Job {
        pub(crate) fn new() -> Option<Self> {
            // SAFETY: plain Win32 calls with a handle owned here; the struct is zeroed and
            // only its flags and the priority class are set.
            unsafe {
                let job = Self(Owned(CreateJobObjectW(None, PCWSTR::null()).ok()?));
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PRIORITY_CLASS;
                info.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS.0;
                SetInformationJobObject(
                    job.0.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast::<c_void>(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
                .ok()?;
                Some(job)
            }
        }

        pub(crate) fn add(&self, process: RawHandle) -> bool {
            // SAFETY: the caller owns the process handle during the call.
            unsafe { AssignProcessToJobObject(self.0.0, HANDLE(process)).is_ok() }
        }

        fn add_id(&self, id: u32) -> bool {
            open(id).is_some_and(|process| self.add(process.0.0))
        }

        /// Adds the children `root` made before it was in the job. The pty library cannot
        /// start a process that waits, so there is a moment in which that can happen.
        pub(crate) fn adopt(&self, root: u32) {
            let Some(born) = open(root).and_then(|p| created(&p)) else { return };
            let all = processes();
            let mut family = vec![root];
            let mut next = 0;
            while let Some(parent) = family.get(next).copied() {
                next += 1;
                for process in all.iter().filter(|p| p.parent == parent) {
                    // A number can be used again: only what is younger than the root counts.
                    if !family.contains(&process.id)
                        && open(process.id).and_then(|p| created(&p)).is_some_and(|at| at >= born)
                    {
                        self.add_id(process.id);
                        family.push(process.id);
                    }
                }
            }
        }

        /// Adds processes by their numbers (the console hosts of this app).
        pub(crate) fn add_all(&self, ids: &[u32]) {
            for id in ids {
                self.add_id(*id);
            }
        }

        /// The numbers of the processes in the job now.
        pub(crate) fn ids(&self) -> Vec<u32> {
            const MAX: usize = 1024;
            // The struct ends in an array; `usize` keeps the alignment.
            let mut buffer = vec![0usize; size_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() / size_of::<usize>() + MAX];
            // SAFETY: the buffer is aligned and as long as it is said to be; Windows writes
            // at most that much and says how many entries it filled.
            unsafe {
                let list = buffer.as_mut_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
                let length = (buffer.len() * size_of::<usize>()) as u32;
                if QueryInformationJobObject(Some(self.0.0), JobObjectBasicProcessIdList, list.cast(), length, None)
                    .is_err()
                {
                    return Vec::new();
                }
                let count = ((*list).NumberOfProcessIdsInList as usize).min(MAX);
                let first = (&raw const (*list).ProcessIdList).cast::<usize>();
                std::slice::from_raw_parts(first, count).iter().map(|id| *id as u32).collect()
            }
        }

        pub(crate) fn kill(&self) {
            // SAFETY: the handle is owned by `self`.
            unsafe {
                let _ = TerminateJobObject(self.0.0, 1);
            }
        }

        /// Ends everything and waits until it has ended: Windows only starts the end with
        /// [`Job::kill`], and until then a process can still hold its folder. It gives up
        /// after `limit`, for a process that hangs in a driver.
        pub(crate) fn kill_and_wait(&self, limit: Duration) {
            let deadline = Instant::now() + limit;
            // Opened before the end, so a number that is used again cannot be meant.
            let running: Vec<Owned> = self.ids().into_iter().filter_map(waitable).collect();
            self.kill();
            for process in running {
                let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
                // SAFETY: the handle is open and allows to wait for it.
                unsafe { WaitForSingleObject(process.0, left) };
            }
            // What was started between the list and the end.
            while !self.ids().is_empty() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn open(id: u32) -> Option<Owned> {
        let access = PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: the returned handle is owned by the caller through `Owned`.
        unsafe { OpenProcess(access, false, id).ok().map(Owned) }
    }

    fn waitable(id: u32) -> Option<Owned> {
        // SAFETY: the returned handle is owned by the caller through `Owned`.
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, id).ok().map(Owned) }
    }

    fn created(process: &Owned) -> Option<u64> {
        let (mut at, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
        let [exit, kernel, user] = &mut other;
        // SAFETY: four valid places to write to and a handle that is open.
        unsafe { GetProcessTimes(process.0, &mut at, exit, kernel, user).ok()? };
        Some(u64::from(at.dwHighDateTime) << 32 | u64::from(at.dwLowDateTime))
    }

    struct Entry {
        id: u32,
        parent: u32,
        name: String,
    }

    fn processes() -> Vec<Entry> {
        let mut list = Vec::new();
        // SAFETY: the snapshot handle is owned here and the entry has its size set.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(Owned) else { return list };
            let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
            while more {
                let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                list.push(Entry {
                    id: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    name: String::from_utf16_lossy(&entry.szExeFile[..end]),
                });
                more = Process32NextW(snapshot.0, &mut entry).is_ok();
            }
        }
        list
    }

    /// The console hosts this app started. Windows starts one per pseudo console, as a child
    /// of the app and not of the shell, and it does most of the work of heavy output.
    pub(crate) fn console_hosts() -> Vec<u32> {
        let own = std::process::id();
        processes()
            .into_iter()
            .filter(|p| p.parent == own && ["conhost.exe", "openconsole.exe"].contains(&p.name.to_lowercase().as_str()))
            .map(|p| p.id)
            .collect()
    }

    /// Lets a process that was started suspended run.
    pub(crate) fn resume(process: u32) -> bool {
        let mut resumed = false;
        // SAFETY: the handles are owned here and the entry has its size set.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map(Owned) else { return false };
            let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
            let mut more = Thread32First(snapshot.0, &mut entry).is_ok();
            while more {
                if entry.th32OwnerProcessID == process
                    && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID).map(Owned)
                {
                    resumed |= ResumeThread(thread.0) != u32::MAX;
                }
                more = Thread32Next(snapshot.0, &mut entry).is_ok();
            }
        }
        resumed
    }

    /// A program started with "new process group" ignores Ctrl+C, and so does everything it
    /// starts. This takes that back for this app, so the programs in a terminal hear it.
    pub(crate) fn hear_ctrl_c() {
        // SAFETY: no handler is given, only the inherited flag changes.
        unsafe {
            let _ = SetConsoleCtrlHandler(None, false);
        }
    }

    /// Keeps the current folder out of the search for libraries while it lives. The pty
    /// library looks for a `conpty.dll` by its name, and a repository must not bring one.
    pub(crate) struct NoLibrariesFromHere;

    impl NoLibrariesFromHere {
        pub(crate) fn new() -> Self {
            // SAFETY: an empty string is the documented way to leave the folder out.
            unsafe {
                let _ = windows::Win32::System::LibraryLoader::SetDllDirectoryW(windows::core::w!(""));
            }
            Self
        }
    }

    impl Drop for NoLibrariesFromHere {
        fn drop(&mut self) {
            // SAFETY: null restores the order Windows starts with.
            unsafe {
                let _ = windows::Win32::System::LibraryLoader::SetDllDirectoryW(PCWSTR::null());
            }
        }
    }
}
