//! Who may join which room: a token as LiveKit reads it (a JWT, signed with HS256), and the pass
//! that a guest gets. Both are secrets while they are valid.
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// How long a token of a member can be used to join. Who is in the room stays.
pub const MEMBER_SECONDS: u64 = 10 * 60;
pub const GUEST_SECONDS: u64 = 60 * 60;
/// How every pass starts, so that a search for secrets can find one.
pub const PASS_START: &str = "commit-bird-pass-";
/// The identity of a guest starts with this. No GitHub login can: it has a dot.
pub const GUEST_START: &str = "guest.";
const PASS_MAX: usize = 8_000;

/// The room of a project. The server learns neither the workspace nor the repository from it, and
/// everybody who has the same two gets the same room: upper and lower case are one at GitHub.
pub fn room_name(workspace: &str, project: &str) -> String {
    // The length keeps "a", "b/c" apart from "a/b", "c".
    let of = Sha256::digest(format!("{}:{workspace}/{project}", workspace.len()).to_lowercase());
    format!("commit-bird-{}", of.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

/// The key of the team's room server.
#[derive(Clone)]
pub struct RoomKey {
    pub id: String,
    pub secret: String,
}

impl std::fmt::Debug for RoomKey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("RoomKey")
    }
}

fn sign(secret: &str, text: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any length is fine");
    mac.update(text.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// A token for one room. What it leaves out would count as allowed, so every right is named: join,
/// publish the microphone and nothing else, hear the others, and send data.
pub fn token(key: &RoomKey, room: &str, identity: &str, name: &str, now: u64, seconds: u64) -> String {
    let rights = json!({
        "roomJoin": true,
        "room": room,
        "canPublish": true,
        "canPublishSources": ["microphone"],
        "canSubscribe": true,
        "canPublishData": true,
        "canUpdateOwnMetadata": false,
        "canSubscribeMetrics": false,
        "roomCreate": false,
        "roomList": false,
        "roomRecord": false,
        "roomAdmin": false,
        "ingressAdmin": false,
        "hidden": false,
        "recorder": false,
        "agent": false,
    });
    let claims = json!({ "iss": key.id, "sub": identity, "name": name, "nbf": now, "exp": now + seconds, "video": rights });
    let text = format!("{}.{}", URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#), URL_SAFE_NO_PAD.encode(claims.to_string()));
    let signature = sign(&key.secret, &text);
    format!("{text}.{signature}")
}

/// What a guest pastes into their own copy of the app.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    #[serde(rename = "a")]
    pub address: String,
    #[serde(rename = "t")]
    pub token: String,
    #[serde(rename = "p", skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
    /// What the room is called where the pass was made, only for the eye.
    #[serde(rename = "n", default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Pass")
    }
}

impl Pass {
    pub fn text(&self) -> String {
        format!("{PASS_START}{}", URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("only text")))
    }

    /// Reads a pass. The server decides if it is valid; a pass that is too old is said here already.
    pub fn read(text: &str, now: u64) -> Result<Self, String> {
        const NO_PASS: &str = "This is not a guest pass. It starts with commit-bird-pass-.";
        let code = text.trim().strip_prefix(PASS_START).filter(|code| code.len() <= PASS_MAX).ok_or(NO_PASS)?;
        let pass: Self = URL_SAFE_NO_PAD.decode(code).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).ok_or("This guest pass is not complete. Copy all of it.")?;
        let claims = pass.claims().ok_or("This guest pass is not complete. Copy all of it.")?;
        if !is_server_address(&pass.address) {
            return Err("This guest pass has no address that the app can use.".into());
        }
        if claims["exp"].as_u64().is_none_or(|end| end <= now) {
            return Err("This guest pass has expired. Ask for a new one.".into());
        }
        Ok(pass)
    }

    fn claims(&self) -> Option<Value> {
        let mut parts = self.token.split('.');
        let (_, claims) = (parts.next()?, parts.next()?);
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims).ok()?).ok()
    }

    /// The room it opens, as the server knows it.
    pub fn room(&self) -> Option<String> {
        self.claims()?["video"]["room"].as_str().map(str::to_string)
    }
}

/// The computer an address leads to, with its port: what a person has to see before the microphone
/// goes there. Only plain letters, so that it cannot look like another one.
pub fn server_host(address: &str) -> Option<&str> {
    let host = address.split_once("://")?.1.split(['/', '?', '#']).next()?;
    (!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:[]".contains(c))).then_some(host)
}

/// Encrypted, or a server on this PC.
pub fn is_server_address(address: &str) -> bool {
    let host = |rest: &str| rest.split(['/', '?', '#']).next().unwrap_or_default().to_string();
    let plain = !address.is_empty() && address.len() <= 300 && !address.contains(|c: char| c.is_whitespace() || c.is_control() || c == '@' || c == '\\');
    let on_this_pc = |host: String| {
        let name = host.rsplit_once(':').map_or(host.as_str(), |(name, port)| if port.chars().all(|c| c.is_ascii_digit()) { name } else { &host });
        ["127.0.0.1", "localhost", "[::1]"].contains(&name)
    };
    plain
        && server_host(address).is_some()
        && match address.split_once("://") {
            Some(("wss" | "https", rest)) => !host(rest).is_empty(),
            Some(("ws" | "http", rest)) => on_this_pc(host(rest)),
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> RoomKey {
        RoomKey { id: "APIkey".into(), secret: "a secret of nobody".into() }
    }

    fn claims(token: &str) -> Value {
        Pass { address: String::new(), token: token.into(), passphrase: None, title: None }.claims().unwrap()
    }

    #[test]
    fn the_signature_is_the_one_of_the_standard() {
        // RFC 4231, test cases 1 and 2.
        let hex = |text: &str| URL_SAFE_NO_PAD.decode(text).unwrap().iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(&sign(&"\u{b}".repeat(20), "Hi There")), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(hex(&sign("Jefe", "what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn the_same_project_is_the_same_room_on_every_pc() {
        let room = room_name("Octo", "octo/Shop");
        assert_eq!(room, room_name("octo", "Octo/shop"));
        let id = room.strip_prefix("commit-bird-").unwrap();
        assert_eq!(id.len(), 32);
        assert!(!room.contains("octo") && !room.contains("shop"));
        assert!(room != room_name("octo", "octo/shop-2") && room_name("a", "b/c") != room_name("a/b", "c"));
    }

    #[test]
    fn a_token_names_every_right_and_lives_ten_minutes() {
        let token = token(&key(), "room-1", "octo", "Octo \"the\" Cat", 1_000, MEMBER_SECONDS);
        let (text, signature) = token.rsplit_once('.').unwrap();
        assert_eq!(signature, sign(&key().secret, text));
        let claims = claims(&token);
        assert_eq!((claims["iss"].as_str(), claims["sub"].as_str(), claims["name"].as_str()), (Some("APIkey"), Some("octo"), Some("Octo \"the\" Cat")));
        assert_eq!((claims["nbf"].as_u64(), claims["exp"].as_u64()), (Some(1_000), Some(1_600)));
        let rights = claims["video"].as_object().unwrap();
        let mut given: Vec<_> = rights.iter().filter(|(_, v)| **v == Value::Bool(true)).map(|(k, _)| k.as_str()).collect();
        given.sort_unstable();
        assert_eq!(given, ["canPublish", "canPublishData", "canSubscribe", "roomJoin"]);
        assert_eq!((rights["room"].as_str(), &rights["canPublishSources"]), (Some("room-1"), &json!(["microphone"])));
        assert!(["roomCreate", "roomList", "roomAdmin", "roomRecord", "hidden", "recorder"].iter().all(|r| rights[*r] == false));
        assert!(!format!("{:?}", key()).contains("secret of"));
    }

    #[test]
    fn a_pass_is_read_again_until_it_expires() {
        let token = token(&key(), "room-1", "guest.7", "Guest", 1_000, GUEST_SECONDS);
        let pass = Pass { address: "wss://rooms.example".into(), token, passphrase: Some("s3cret".into()), title: Some("Checkout".into()) };
        let text = pass.text();
        assert!(text.starts_with(PASS_START) && !text.contains("s3cret") && !format!("{pass:?}").contains("s3cret"));
        assert_eq!(Pass::read(&format!(" {text}\n"), 4_599).as_ref(), Ok(&pass));
        assert_eq!(pass.room().as_deref(), Some("room-1"));
        assert_eq!(Pass::read(&text, 4_600).unwrap_err(), "This guest pass has expired. Ask for a new one.");
        for (wrong, part) in [("https://example.com", "not a guest pass"), (&text[..text.len() - 9], "not complete"), ("commit-bird-pass-", "not complete"), ("commit-bird-pass-e30", "not complete")] {
            assert!(Pass::read(wrong, 2_000).unwrap_err().contains(part), "{wrong}");
        }
        let elsewhere = Pass { address: "ws://rooms.example".into(), ..pass };
        assert!(Pass::read(&elsewhere.text(), 2_000).unwrap_err().contains("no address"));
    }

    #[test]
    fn only_encrypted_servers_or_one_on_this_pc() {
        for good in ["wss://team.livekit.cloud", "https://rooms.example:8443/x", "ws://127.0.0.1:7880", "ws://localhost", "http://[::1]:7880"] {
            assert!(is_server_address(good), "{good}");
        }
        for bad in ["", "team.livekit.cloud", "ws://rooms.example", "ws://127.0.0.1.example", "ws://localhost@example.com", "wss://", "wss://a b", "file://c", "ws://127.0.0.1:80@example.com", "wss://rooms.example%2eevil.example", "wss://r\u{43e}oms.example", "wss://rooms\u{202e}.example"] {
            assert!(!is_server_address(bad), "{bad}");
        }
        assert_eq!(server_host("wss://rooms.example:8443/a?b=good.example"), Some("rooms.example:8443"));
        assert_eq!((server_host("http://[::1]:7880"), server_host("wss://"), server_host("rooms.example")), (Some("[::1]:7880"), None, None));
    }
}
