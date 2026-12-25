//! Reads the messages of a WebSocket that a service offers (RFC 6455). Only what a listener needs:
//! whole text messages, answers to pings, and a ping of its own when nothing is heard. The address
//! can be a key by itself, so it is in no error.
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The largest message that is read.
const MESSAGE_MAX: usize = 8 * 1024 * 1024;
const OPEN_WITHIN: Duration = Duration::from_secs(20);
/// Silence after which the other side is asked whether it is still there, and has as long to answer.
const QUIET: Duration = Duration::from_secs(30);

const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

pub struct Socket {
    io: reqwest::Upgraded,
    /// What arrived and is not a whole frame yet.
    buffer: Vec<u8>,
    quiet: Duration,
}

#[derive(PartialEq, Eq)]
struct Frame {
    last: bool,
    kind: u8,
    data: Vec<u8>,
}

private_debug!(Frame);

/// The first frame in `buffer`, which loses it. `None` when it is not whole yet.
fn take_frame(buffer: &mut Vec<u8>) -> Result<Option<Frame>, String> {
    let [first, second, ..] = buffer[..] else { return Ok(None) };
    // No extension was agreed on, and a server does not mask.
    if first & 0x70 != 0 || second & 0x80 != 0 {
        return Err("The connection sent something unexpected.".into());
    }
    let (kind, short) = (first & 0x0f, usize::from(second & 0x7f));
    let (head, size) = match short {
        126 if buffer.len() < 4 => return Ok(None),
        126 => (4, usize::from(u16::from_be_bytes([buffer[2], buffer[3]]))),
        127 if buffer.len() < 10 => return Ok(None),
        127 => (10, usize::try_from(u64::from_be_bytes(buffer[2..10].try_into().expect("eight bytes"))).unwrap_or(usize::MAX)),
        size => (2, size),
    };
    if size > MESSAGE_MAX || (kind >= CLOSE && (size > 125 || first & 0x80 == 0)) {
        return Err("The connection sent something unexpected.".into());
    }
    if buffer.len() < head + size {
        return Ok(None);
    }
    let data = buffer[head..head + size].to_vec();
    buffer.drain(..head + size);
    Ok(Some(Frame { last: first & 0x80 != 0, kind, data }))
}

/// A short frame to the server. It has to be masked; the mask keeps no secret.
fn control(kind: u8, data: &[u8]) -> Vec<u8> {
    let mask: [u8; 4] = uuid::Uuid::new_v4().as_bytes()[..4].try_into().expect("four bytes");
    let mut frame = vec![0x80 | kind, 0x80 | data.len() as u8];
    frame.extend(mask);
    frame.extend(data.iter().zip(mask.iter().cycle()).map(|(byte, mask)| byte ^ mask));
    frame
}

/// The answer a server has to give to `key`.
pub fn accept(key: &str) -> String {
    // SHA-1 protects nothing here: it only shows that the other side speaks this protocol.
    STANDARD.encode(sha1_smol::Sha1::from(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11")).digest().bytes())
}

/// `wss://` as the address of the request that opens it. Unencrypted only on this PC.
fn request_address(address: &str) -> Option<String> {
    let address = match address.split_once("://")? {
        ("wss", rest) => format!("https://{rest}"),
        ("ws", rest) => format!("http://{rest}"),
        _ => return None,
    };
    let host = reqwest::Url::parse(&address).ok()?.host_str()?.to_string();
    (address.starts_with("https://") || matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")).then_some(address)
}

impl Socket {
    /// `client` must speak HTTP/1.1 only.
    pub async fn open(client: &reqwest::Client, address: &str) -> Result<Self, String> {
        let failed = || "The live connection could not be opened.".to_string();
        let key = STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
        let request = client
            .get(request_address(address).ok_or_else(failed)?)
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", &key);
        let open = async {
            let response = request.send().await.map_err(|_| failed())?;
            let right = response.status().as_u16() == 101 && response.headers().get("sec-websocket-accept").is_some_and(|v| v.as_bytes() == accept(&key).as_bytes());
            if right { response.upgrade().await.map_err(|_| failed()) } else { Err(failed()) }
        };
        let io = tokio::time::timeout(OPEN_WITHIN, open).await.map_err(|_| failed())??;
        Ok(Self { io, buffer: Vec::new(), quiet: QUIET })
    }

    /// The next text message. `Ok(None)` when the other side closed the connection in order.
    pub async fn next(&mut self) -> Result<Option<String>, String> {
        let lost = || "The live connection was lost.".to_string();
        let mut message = Vec::new();
        // The kind of the message that is being put together.
        let mut open = None;
        let mut asked = false;
        loop {
            while let Some(frame) = take_frame(&mut self.buffer)? {
                asked = false;
                match frame.kind {
                    PING => self.io.write_all(&control(PONG, &frame.data)).await.map_err(|_| lost())?,
                    PONG => {}
                    CLOSE => {
                        let _ = self.io.write_all(&control(CLOSE, &frame.data[..frame.data.len().min(2)])).await;
                        return Ok(None);
                    }
                    kind @ 0..=2 => {
                        if (kind == 0) != open.is_some() || message.len() + frame.data.len() > MESSAGE_MAX {
                            return Err("The connection sent something unexpected.".into());
                        }
                        message.extend(frame.data);
                        let first = *open.get_or_insert(kind);
                        if frame.last {
                            let whole = std::mem::take(&mut message);
                            open = None;
                            if first == TEXT {
                                return String::from_utf8(whole).map(Some).map_err(|_| lost());
                            }
                        }
                    }
                    _ => return Err("The connection sent something unexpected.".into()),
                }
            }
            match tokio::time::timeout(self.quiet, self.io.read_buf(&mut self.buffer)).await {
                Ok(Ok(0)) | Ok(Err(_)) => return Err(lost()),
                Ok(Ok(_)) => {}
                Err(_) if asked => return Err(lost()),
                Err(_) => {
                    asked = true;
                    self.io.write_all(&control(PING, b"")).await.map_err(|_| lost())?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    fn frame(first: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![first];
        match data.len() {
            n if n < 126 => out.push(n as u8),
            n if n < 65_536 => out.extend([126, (n >> 8) as u8, n as u8]),
            n => {
                out.push(127);
                out.extend((n as u64).to_be_bytes());
            }
        }
        out.extend(data);
        out
    }

    #[test]
    fn the_handshake_answer_is_that_of_the_standard() {
        assert_eq!(accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn frames_are_read_in_any_pieces_and_refused_when_they_are_wrong() {
        for size in [0, 125, 126, 65_535, 70_000] {
            let whole = frame(0x81, &vec![b'x'; size]);
            let mut buffer = Vec::new();
            for byte in &whole[..whole.len() - 1] {
                buffer.push(*byte);
            }
            assert_eq!(take_frame(&mut buffer).unwrap(), None);
            buffer.extend([whole[whole.len() - 1], 0x89, 0]);
            assert_eq!(take_frame(&mut buffer).unwrap().unwrap().data.len(), size);
            assert_eq!(take_frame(&mut buffer).unwrap().unwrap().kind, PING);
            assert!(buffer.is_empty());
        }
        // Reserved bits, a masked frame, a ping in pieces, and a size nobody may ask for.
        for wrong in [vec![0xc1, 0], vec![0x81, 0x80], vec![0x09, 0], [vec![0x81, 127], vec![0xff; 8]].concat()] {
            let mut buffer = wrong.clone();
            buffer.resize(16, 0);
            assert!(take_frame(&mut buffer).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn only_this_pc_is_talked_to_without_encryption() {
        assert_eq!(request_address("wss://a.example/x?t=1").as_deref(), Some("https://a.example/x?t=1"));
        assert_eq!(request_address("ws://127.0.0.1:5/x").as_deref(), Some("http://127.0.0.1:5/x"));
        for bad in ["ws://a.example/x", "ws://127.0.0.1.evil.example/", "https://a.example", "nothing"] {
            assert_eq!(request_address(bad), None, "{bad}");
        }
    }

    /// Answers the handshake, sends `frames` and returns what the client wrote after it.
    async fn served(frames: Vec<u8>, wrong: bool) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("ws://{}/live", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut io, _): (TcpStream, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(io.read_u8().await.unwrap());
            }
            let head = String::from_utf8(head).unwrap();
            let key = head.lines().find_map(|l| l.to_lowercase().starts_with("sec-websocket-key").then(|| l.split_once(": ").unwrap().1.to_string())).unwrap();
            let answer = if wrong { "AAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string() } else { accept(&key) };
            io.write_all(format!("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {answer}\r\n\r\n").as_bytes()).await.unwrap();
            let _ = io.write_all(&frames).await;
            let mut written = Vec::new();
            let _ = io.read_to_end(&mut written).await;
            written
        });
        (address, server)
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().http1_only().build().unwrap()
    }

    #[tokio::test]
    async fn messages_come_whole_and_pings_are_answered() {
        let frames = [frame(0x89, b"hi"), frame(0x81, "Olá".as_bytes()), frame(0x01, b"in "), frame(0x8a, b""), frame(0x80, b"pieces"), frame(0x82, b"\x00\x01"), frame(0x88, &[3, 232])].concat();
        let (address, server) = served(frames, false).await;
        let mut socket = Socket::open(&client(), &address).await.unwrap();
        assert_eq!(socket.next().await.unwrap().as_deref(), Some("Olá"));
        assert_eq!(socket.next().await.unwrap().as_deref(), Some("in pieces"));
        assert_eq!(socket.next().await.unwrap(), None);
        drop(socket);
        let written = server.await.unwrap();
        // A pong with the same two bytes, masked, and then the close.
        assert_eq!((written[0], written[1], written[2] ^ written[6], written[3] ^ written[7]), (0x8a, 0x82, b'h', b'i'));
        assert_eq!(written[8], 0x88);
    }

    #[tokio::test]
    async fn a_wrong_answer_and_a_lost_line_are_errors_without_the_address() {
        let (address, _server) = served(Vec::new(), true).await;
        let error = Socket::open(&client(), &address).await.err().unwrap();
        assert_eq!(error, "The live connection could not be opened.");
        let (address, _server) = served(frame(0x81, b"one"), false).await;
        let mut socket = Socket::open(&client(), &address).await.unwrap();
        assert_eq!(socket.next().await.unwrap().as_deref(), Some("one"));
        // Nothing more comes, and no answer to the question whether somebody is there.
        socket.quiet = Duration::from_millis(40);
        assert_eq!(socket.next().await.unwrap_err(), "The live connection was lost.");
    }
}
