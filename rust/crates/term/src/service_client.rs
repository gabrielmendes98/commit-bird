use super::*;
use crate::{Event, Start};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::net::Shutdown;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

type Events = Box<dyn Fn(Event) + Send>;
type Request = (Input, usize);

#[derive(Default)]
struct State {
    screen: Snapshot,
    selection: Option<String>,
    exit: Option<Exit>,
    query: Option<mpsc::Sender<Vec<u32>>>,
}

/// The view's end of an attachment. No network I/O on the render or input path.
pub struct Client {
    state: Arc<Mutex<State>>,
    tx: mpsc::SyncSender<Request>,
    waiting: Arc<AtomicUsize>,
    socket: Arc<TcpStream>,
    owner: Option<(Location, [u8; 32])>,
    released: AtomicBool,
    querying: Mutex<()>,
}

impl Client {
    /// A disposable session for the UI benchmarks.
    pub fn start(start: Start, events: impl Fn(Event) + Send + 'static) -> io::Result<Self> {
        Self::spawn(&std::env::current_exe()?, None, start, events)
    }

    pub fn spawn(
        executable: &Path,
        location: Option<Location>,
        start: Start,
        events: impl Fn(Event) + Send + 'static,
    ) -> io::Result<Self> {
        let key = random()?;
        let setup = Bootstrap {
            key,
            shell: start.shell.id.to_owned(),
            cwd: start.cwd,
            size: start.size,
            env: start.env,
            run: start.run,
            clean: start.clean,
            palette: start.palette,
            location: location.as_ref().map(|l| l.file.clone()),
        };
        let mut child = crate::session::spawn_owner(executable, FLAG)?;
        let mut input = child.stdin.take().ok_or_else(invalid)?;
        let mut output = child.stdout.take().ok_or_else(invalid)?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        send(&mut input, &setup)?;
        drop(input);
        let port = receive(&mut output)?;
        if let Some(l) = &location {
            let lease = Lease {
                shell: setup.shell,
                scope: l.scope.clone(),
                port,
                key,
            };
            commit_bird_core::history::write_private_json(&l.file, &lease).map_err(io::Error::other)?;
        }
        let connection = Self::connect(port, key, location.clone(), Box::new(events));
        if connection.is_err()
            && let Some(l) = location
        {
            l.forget(&key);
        }
        connection
    }

    /// Never starts a program, including when the owner no longer exists.
    pub fn attach(location: Location, events: impl Fn(Event) + Send + 'static) -> io::Result<Self> {
        let lease = location.read()?;
        let result = Self::connect(lease.port, lease.key, Some(location.clone()), Box::new(events));
        if let Err(e) = &result
            && e.kind() == io::ErrorKind::ConnectionRefused
        {
            location.forget(&lease.key);
        }
        result
    }

    fn connect(port: u16, key: [u8; 32], location: Option<Location>, events: Events) -> io::Result<Self> {
        let mut socket = TcpStream::connect_timeout(&(LOCAL, port).into(), TIMEOUT)?;
        authenticate(&mut socket, &key, false)?;
        socket.set_read_timeout(Some(TIMEOUT * 5))?;
        let Output::Screen(screen, selection) = receive(&mut socket)? else {
            return Err(invalid());
        };
        socket.set_read_timeout(None)?;
        let (tx, rx) = mpsc::sync_channel::<Request>(1024);
        let state = Arc::new(Mutex::new(State {
            screen,
            selection,
            ..State::default()
        }));
        let waiting = Arc::new(AtomicUsize::new(0));
        // Share one non-inheritable socket. Duplicating it on Windows
        // can give a subsequently spawned helper an inheritable handle.
        let socket = Arc::new(socket);
        let writer = socket.clone();
        let reader = socket.clone();
        let pending = waiting.clone();
        std::thread::spawn(move || {
            while let Ok((input, size)) = rx.recv() {
                pending.fetch_sub(size, Ordering::Relaxed);
                if send(&mut &*writer, &input).is_err() {
                    break;
                }
            }
            let _ = writer.shutdown(Shutdown::Write);
        });
        let incoming = state.clone();
        let owner = location.map(|l| (l, key));
        let lease = owner.clone();
        std::thread::spawn(move || {
            events(Event::Changed);
            loop {
                let event = match receive::<Output>(&mut &*reader) {
                    Ok(Output::Screen(screen, selection)) => {
                        let mut state = incoming.lock().unwrap();
                        state.screen = screen;
                        state.selection = selection;
                        Event::Changed
                    }
                    Ok(Output::Processes(ids)) => {
                        if let Some(tx) = incoming.lock().unwrap().query.take() {
                            let _ = tx.send(ids);
                        }
                        continue;
                    }
                    Ok(Output::Title(title)) => Event::Title(title),
                    Ok(Output::Bell) => Event::Bell,
                    result => {
                        let exit = match result {
                            Ok(Output::Exited(exit)) => {
                                if let Some((l, key)) = &lease {
                                    l.forget(key);
                                }
                                exit
                            }
                            _ => Exit { code: 1, killed: false },
                        };
                        let mut state = incoming.lock().unwrap();
                        state.exit = Some(exit);
                        state.query = None;
                        drop(state);
                        events(Event::Exited {
                            code: exit.code,
                            killed: exit.killed,
                        });
                        return;
                    }
                };
                events(event);
            }
        });
        Ok(Self {
            state,
            tx,
            waiting,
            socket,
            owner,
            released: AtomicBool::new(false),
            querying: Mutex::new(()),
        })
    }

    fn request(&self, input: Input) -> bool {
        let size = match &input {
            Input::Paste(s) | Input::Write(s) => s.len(),
            _ => 0,
        };
        if self.released.load(Ordering::Acquire) || !self.is_running() {
            return false;
        }
        if self.waiting.fetch_add(size, Ordering::Relaxed) + size <= 8 * 1024 * 1024
            && self.tx.try_send((input, size)).is_ok()
        {
            return true;
        }
        self.waiting.fetch_sub(size, Ordering::Relaxed);
        false
    }

    pub fn write(&self, bytes: &[u8]) -> bool {
        !bytes.is_empty() && bytes.len() <= 8 * 1024 * 1024 && self.request(Input::Write(STANDARD.encode(bytes)))
    }

    pub fn key(&self, key: Key, modifiers: Modifiers) -> bool {
        crate::keys::encode(key, modifiers, false).is_some() && self.request(Input::Key(key, modifiers))
    }

    pub fn paste(&self, text: &str) -> bool {
        !text.is_empty() && text.len() <= crate::session::PASTE_MAX && self.request(Input::Paste(text.to_owned()))
    }

    pub fn focus(&self, on: bool) {
        self.request(Input::Focus(on));
    }
    pub fn scroll(&self, n: i32) {
        self.request(Input::Scroll(n));
    }
    pub fn scroll_to_bottom(&self) {
        self.request(Input::Bottom);
    }
    pub fn wheel(&self, n: i32, at: CellPoint) {
        self.request(Input::Wheel(n, at));
    }
    pub fn resize(&self, columns: u16, rows: u16) {
        self.request(Input::Resize(columns, rows));
    }
    pub fn select_start(&self, at: CellPoint) {
        self.request(Input::Start(at));
    }
    pub fn select_extend(&self, at: CellPoint) {
        self.request(Input::Extend(at));
    }
    pub fn select_word(&self, at: CellPoint) {
        self.request(Input::Word(at));
    }
    pub fn select_line(&self, at: CellPoint) {
        self.request(Input::Line(at));
    }
    pub fn select_all(&self) {
        self.request(Input::All);
    }
    pub fn select_clear(&self) {
        self.request(Input::Clear);
    }
    pub fn set_palette(&self, p: Palette) {
        self.request(Input::Palette(p));
    }
    pub fn selected_text(&self) -> Option<String> {
        self.state.lock().unwrap().selection.clone()
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().screen.clone()
    }
    pub fn generation(&self) -> u64 {
        self.state.lock().unwrap().screen.generation
    }
    pub fn exit(&self) -> Option<Exit> {
        self.state.lock().unwrap().exit
    }
    pub fn is_running(&self) -> bool {
        self.exit().is_none()
    }

    /// Only called on worker threads. Serialize queries from status, handoff and quit.
    pub fn processes(&self) -> Vec<u32> {
        let _guard = self.querying.lock().unwrap();
        let (tx, rx) = mpsc::channel();
        self.state.lock().unwrap().query = Some(tx);
        if !self.request(Input::Processes) {
            return vec![];
        }
        rx.recv_timeout(TIMEOUT).unwrap_or_default()
    }

    pub fn detach(&self) {
        if !self.released.swap(true, Ordering::AcqRel) {
            let _ = self.socket.shutdown(Shutdown::Both);
        }
    }

    pub fn kill(&self) {
        if !self.released.swap(true, Ordering::AcqRel) {
            if let Some((l, key)) = &self.owner {
                l.forget(key);
            }
            if self.tx.try_send((Input::Kill, 0)).is_err() {
                let _ = self.socket.shutdown(Shutdown::Both);
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.kill();
    }
}
