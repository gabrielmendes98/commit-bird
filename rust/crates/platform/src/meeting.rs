//! Classify OS audio-session metadata locally. Browser preview and joined audio
//! can be identical. Only an in-call button can promote a browser candidate.
//! No window titles, URLs, transcripts or audio samples are needed.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Client {
    Zoom = 0,
    Teams = 1,
    Webex = 2,
    FaceTime = 3,
    Slack = 4,
    Discord = 5,
    WhatsApp = 6,
    Chrome = 7,
    Edge = 8,
    Firefox = 9,
    Safari = 10,
    Brave = 11,
    Opera = 12,
    Vivaldi = 13,
    Arc = 14,
    WebView = 15,
}

impl Client {
    // Bit positions are persisted in the device settings. Append new clients.
    pub const ALL: [Self; 16] = [
        Self::Zoom, Self::Teams, Self::Webex, Self::FaceTime, Self::Slack, Self::Discord, Self::WhatsApp, Self::Chrome, Self::Edge, Self::Firefox, Self::Safari, Self::Brave, Self::Opera, Self::Vivaldi, Self::Arc, Self::WebView,
    ];

    pub fn bit(self) -> u32 { 1 << self as u8 }

    /// Fixed labels only. A browser's audio graph cannot identify a particular tab or site.
    pub fn label(self) -> &'static str {
        use Client::*;
        match self {
            Zoom => "Zoom",
            Teams => "Microsoft Teams",
            Webex => "Webex",
            FaceTime => "FaceTime",
            Slack => "Slack",
            Discord => "Discord",
            WhatsApp => "WhatsApp",
            Chrome => "Chrome",
            Edge => "Microsoft Edge",
            Firefox => "Firefox",
            Safari => "Safari",
            Brave => "Brave",
            Opera => "Opera",
            Vivaldi => "Vivaldi",
            Arc => "Arc",
            WebView => "a web app",
        }
    }

    fn dedicated(self) -> bool {
        matches!(self, Self::Teams | Self::Zoom | Self::Webex | Self::FaceTime)
    }

    fn browser(self) -> bool {
        use Client::*;
        matches!(self, Chrome | Edge | Firefox | Safari | Brave | Opera | Vivaldi | Arc | WebView)
    }
}

// Exact button names only. A generic "Leave", microphone, camera or Join
// control also occurs outside meetings. Unknown locales stay quiet.
#[cfg(any(windows, target_os = "macos", test))]
const CALL_BUTTONS: &[&str] = &[
    "Leave call", "Leave meeting", "Hang up", "End call",
    "Sair da chamada", "Sair da reunião", "Encerrar chamada", "Desligar chamada",
    "Salir de la llamada", "Abandonar la llamada", "Salir de la reunión",
    "Quitter l'appel", "Quitter l’appel", "Quitter la réunion",
    "Anruf verlassen", "Anruf beenden", "Besprechung verlassen",
    "Abbandona la chiamata", "Termina chiamata", "Gesprek verlaten",
    "通話から退出", "通話を終了", "退出通话", "離開通話", "통화 종료",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    Call(Client),
    /// Both streams are live, but we cannot confirm a joined browser call.
    BrowserAudio(Client),
    Quiet,
    Unavailable,
}

pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        return macos::supported();
    }
    #[cfg(not(target_os = "macos"))]
    {
        cfg!(windows)
    }
}

/// Always run off the GUI thread. Missing permission or a disappearing endpoint is
/// not evidence of a new call.
pub fn scan() -> Scan { scan_excluding(0) }

pub fn scan_excluding(excluded: u32) -> Scan {
    #[cfg(windows)]
    {
        windows::scan(excluded)
    }
    #[cfg(target_os = "macos")]
    {
        macos::scan(excluded)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = excluded;
        Scan::Unavailable
    }
}

#[derive(Default)]
#[repr(C)]
struct Activity {
    // Combine separate input/output helpers of the same client, never different browsers.
    input: u32,
    output: u32,
}

impl Activity {
    fn client(name: &str) -> Option<Client> {
        use Client::*;
        let name = name.to_ascii_lowercase();
        let base = name.strip_suffix(".exe").unwrap_or(&name);
        let base = base.strip_suffix(".helper.renderer").or_else(|| base.strip_suffix(".helper")).unwrap_or(base);
        Some(match base {
            "zoom" | "us.zoom.xos" | "us.zoom.zoom" | "caphost" => Zoom,
            "teams" | "ms-teams" | "com.microsoft.teams" | "com.microsoft.teams2" => Teams,
            "webex"
            | "webexmta"
            | "atmgr"
            | "ciscocollabhost"
            | "ciscowebexstart"
            | "com.cisco.webexmeetingsapp"
            | "com.cisco.webex2"
            | "com.cisco.webex" => Webex,
            "com.apple.facetime" => FaceTime,
            "slack" | "com.tinyspeck.slackmacgap" => Slack,
            "discord" | "discordcanary" | "discordptb" | "com.hnc.discord" => Discord,
            "whatsapp" | "net.whatsapp.whatsapp" | "com.whatsapp.whatsapp" => WhatsApp,
            "chrome" | "com.google.chrome" => Chrome,
            "msedge" | "com.microsoft.edgemac" => Edge,
            "firefox" | "org.mozilla.firefox" => Firefox,
            "com.apple.safari" => Safari,
            "brave" | "com.brave.browser" => Brave,
            "opera" | "com.operasoftware.opera" => Opera,
            "vivaldi" | "com.vivaldi.vivaldi" => Vivaldi,
            "arc" | "company.thebrowser.browser" => Arc,
            "msedgewebview2" | "com.apple.webkit.gpu" | "com.apple.webkit.webcontent" => WebView,
            _ => return None,
        })
    }

    fn add(&mut self, name: &str, input: bool, output: bool) {
        let Some(client) = Self::client(name) else { return };
        if input {
            self.input |= 1 << client as u32;
        }
        if output {
            self.output |= 1 << client as u32;
        }
    }

    fn exclude(&mut self, clients: u32) {
        self.input &= !clients;
        self.output &= !clients;
    }

    fn result(&self, mut joined: impl FnMut(Client) -> bool) -> Scan {
        // Dedicated clients often have no output stream until the other side speaks.
        // For general apps, a mic test, voice memo or playing a video alone is insufficient.
        let mut preview = Scan::Quiet;
        for client in Client::ALL {
            let mask = client.bit();
            if self.input & mask != 0 && (client.dedicated() || self.output & mask != 0) {
                if client.browser() && !joined(client) {
                    if preview == Scan::Quiet {
                        preview = Scan::BrowserAudio(client);
                    }
                    continue;
                }
                return Scan::Call(client);
            }
        }
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_excluded_clients_before_inspecting_windows() {
        let mut active = Activity::default();
        for app in ["Zoom", "chrome", "msedge", "firefox"] {
            active.add(app, true, true);
        }
        active.exclude(Client::Zoom.bit() | Client::Edge.bit());
        assert_eq!(active.result(|c| {
            assert_ne!(c, Client::Edge);
            c == Client::Firefox
        }), Scan::Call(Client::Firefox));
        active.exclude(Client::Firefox.bit());
        assert_eq!(active.result(|_| false), Scan::BrowserAudio(Client::Chrome));
    }

    #[test]
    fn reject_music_notifications_and_unrelated_apps() {
        let mut a = Activity::default();
        for name in ["Zoom.exe", "ms-teams.exe", "com.cisco.webex", "firefox.exe"] {
            a.add(name, false, true);
        }
        for name in ["game.exe", "commit-bird.exe", "not-zoom.exe", "com.google.chrome.unrelated"] {
            a.add(name, true, true);
        }
        a.add("chrome.exe", true, false);
        a.add("Slack.exe", true, false);
        assert_eq!(a.result(|_| panic!("no browser with both streams")), Scan::Quiet);
        a.add("CHROME.EXE", false, true);
        assert_eq!(a.result(|_| false), Scan::BrowserAudio(Client::Chrome));
        assert_eq!(a.result(|_| true), Scan::Call(Client::Chrome));
    }

    #[test]
    fn dedicated_client_wins_and_known_mac_helpers_match() {
        let mut a = Activity::default();
        a.add("com.google.Chrome.helper.renderer", true, false);
        a.add("com.google.Chrome", false, true);
        assert_eq!(a.result(|_| true), Scan::Call(Client::Chrome));
        a.add("com.microsoft.teams2", true, false);
        assert_eq!(a.result(|_| panic!("dedicated client wins")), Scan::Call(Client::Teams));
        a.add("Zoom.EXE", true, true);
        assert_eq!(a.result(|_| panic!("dedicated client wins")), Scan::Call(Client::Zoom));
    }

    #[test]
    fn preview_cannot_mask_another_browser_and_join_controls_do_not_count() {
        for preview in ["Join now", "Participar agora sem câmera", "Turn off microphone", "Leave"] {
            assert!(!CALL_BUTTONS.contains(&preview));
        }
        for joined in ["Sair da chamada", "Leave call"] {
            assert!(CALL_BUTTONS.contains(&joined));
        }
        let mut a = Activity::default();
        a.add("chrome.exe", true, true);
        a.add("firefox.exe", true, true);
        assert_eq!(a.result(|client| client == Client::Firefox), Scan::Call(Client::Firefox));
        a.add("com.tinyspeck.slackmacgap", true, true);
        assert_eq!(a.result(|_| panic!("chat apps use audio")), Scan::Call(Client::Slack));
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn native_scan_can_be_repeated_on_a_worker() {
        std::thread::spawn(|| {
            let _ = scan();
            let _ = scan();
        })
        .join()
        .unwrap();
    }
}
