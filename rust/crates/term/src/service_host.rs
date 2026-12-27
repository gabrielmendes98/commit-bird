use super::*;
use crate::{Event, Session, Start};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::net::{Shutdown, TcpListener};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

pub fn serve() {
    let _ = run();
}

fn run() -> io::Result<()> {
    let setup: Bootstrap = receive(&mut io::stdin().lock())?;
    let shell = crate::shells()
        .into_iter()
        .find(|s| s.id == setup.shell)
        .ok_or_else(invalid)?;
    let listener = TcpListener::bind((LOCAL, 0))?;
    listener.set_nonblocking(true)?;
    send(&mut io::stdout().lock(), &listener.local_addr()?.port())?;
    let registered = || {
        setup.location.as_ref().is_none_or(|file| {
            let Ok(file) = std::fs::File::open(file) else {
                return false;
            };
            serde_json::from_reader::<_, Lease>(file.take(64 * 1024)).is_ok_and(|l| l.key == setup.key)
        })
    };
    let first = accept(&listener, &setup.key, {
        let until = Instant::now() + TIMEOUT * 5;
        move || Instant::now() < until
    })?;
    if !registered() {
        return Err(invalid());
    }
    let start = Start {
        shell,
        cwd: setup.cwd,
        size: setup.size,
        env: setup.env,
        run: setup.run,
        clean: setup.clean,
        palette: setup.palette,
    };
    // Session coalesces output at 60 Hz. While detached it keeps the same
    // bounded grid and answers the program, without allocating any UI frames.
    let attached = Arc::new(Mutex::new(None::<mpsc::SyncSender<Notice>>));
    let events = attached.clone();
    let session = Session::start(start, move |event| {
        if let Some(tx) = events.lock().unwrap().as_ref() {
            let _ = tx.try_send(if event == Event::Bell {
                Notice::Bell
            } else {
                Notice::Refresh
            });
        }
    })
    .map_err(io::Error::other)?;
    let mut socket = first;
    loop {
        let (tx, rx) = mpsc::sync_channel(8);
        *attached.lock().unwrap() = Some(tx.clone());
        let _ = connection(&mut socket, &session, tx, rx);
        *attached.lock().unwrap() = None;
        drop(socket);
        if setup.location.is_none() || !session.is_running() {
            break;
        }
        // Check periodically for an explicitly removed/replaced lease. A
        // crashed or upgraded desktop alone is not a reason to kill a job.
        let mut check = Instant::now();
        socket = accept(&listener, &setup.key, || {
            if !session.is_running() {
                return false;
            }
            if Instant::now() >= check {
                check = Instant::now() + Duration::from_secs(5);
                return registered();
            }
            true
        })?;
    }
    Ok(())
}

fn accept(listener: &TcpListener, key: &[u8; 32], mut keep: impl FnMut() -> bool) -> io::Result<TcpStream> {
    let mut delay = Duration::from_millis(2);
    while keep() {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false)?;
                if authenticate(&mut stream, key, true).is_ok() {
                    return Ok(stream);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(delay);
                delay = (delay * 2).min(Duration::from_millis(180));
            }
            Err(e) => return Err(e),
        }
    }
    Err(invalid())
}

enum Notice {
    Refresh,
    Bell,
    Processes,
    Disconnect,
}

fn connection(
    stream: &mut TcpStream,
    session: &Session,
    tx: mpsc::SyncSender<Notice>,
    rx: mpsc::Receiver<Notice>,
) -> io::Result<()> {
    let mut reader = stream.try_clone()?;
    std::thread::scope(|scope| {
        scope.spawn(move || {
            while let Ok(input) = receive::<Input>(&mut reader) {
                match input {
                    Input::Write(bytes) => {
                        if let Ok(raw) = STANDARD.decode(bytes) {
                            session.write(&raw);
                        }
                    }
                    Input::Paste(s) => {
                        session.paste(&s);
                    }
                    Input::Key(k, m) => {
                        session.key(k, m);
                    }
                    Input::Resize(c, r) => session.resize(c, r),
                    Input::Focus(f) => session.focus(f),
                    Input::Scroll(n) => session.scroll(n),
                    Input::Bottom => session.scroll_to_bottom(),
                    Input::Wheel(n, p) => session.wheel(n, p),
                    Input::Start(p) => session.select_start(p),
                    Input::Word(p) => session.select_word(p),
                    Input::Line(p) => session.select_line(p),
                    Input::Extend(p) => session.select_extend(p),
                    Input::All => session.select_all(),
                    Input::Clear => session.select_clear(),
                    Input::Palette(p) => session.set_palette(p),
                    Input::Processes => {
                        if tx.send(Notice::Processes).is_err() {
                            break;
                        }
                    }
                    Input::Kill => {
                        session.kill();
                        break;
                    }
                }
            }
            let _ = tx.send(Notice::Disconnect);
        });
        let result = draw(stream, session, rx);
        let _ = stream.shutdown(Shutdown::Both);
        result
    })
}

fn draw(stream: &mut TcpStream, session: &Session, rx: mpsc::Receiver<Notice>) -> io::Result<()> {
    let mut title = String::new();
    let mut generation = 0;
    loop {
        if session.generation() != generation {
            let screen = session.snapshot();
            generation = screen.generation;
            send(stream, &Output::Screen(screen, session.selected_text()))?;
        }
        let current = session.title();
        if title != current {
            send(stream, &Output::Title(current.clone()))?;
            title = current;
        }
        if let Some(exit) = session.exit() {
            return send(stream, &Output::Exited(exit));
        }
        match rx.recv() {
            Ok(Notice::Processes) => send(stream, &Output::Processes(session.processes()))?,
            Ok(Notice::Bell) => send(stream, &Output::Bell)?,
            Ok(Notice::Refresh) => {}
            Ok(Notice::Disconnect) | Err(_) => return Ok(()),
        }
    }
}
