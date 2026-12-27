//! Classify OS audio-session metadata locally. No audio clients, window titles,
//! browser history, calendar data, device samples or process names leave this module.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Zoom,
    Teams,
    Webex,
    FaceTime,
    Slack,
    Discord,
    WhatsApp,
    Chrome,
    Edge,
    Firefox,
    Safari,
    Brave,
    Opera,
    Vivaldi,
    Arc,
    WebView,
}

impl Client {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    Call(Client),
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
pub fn scan() -> Scan {
    #[cfg(windows)]
    {
        windows::scan()
    }
    #[cfg(target_os = "macos")]
    {
        macos::scan()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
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
    fn add(&mut self, name: &str, input: bool, output: bool) {
        use Client::*;
        let name = name.to_ascii_lowercase();
        let base = name.strip_suffix(".exe").unwrap_or(&name);
        let base = base.strip_suffix(".helper.renderer").or_else(|| base.strip_suffix(".helper")).unwrap_or(base);
        let client = match base {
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
            _ => return,
        };
        if input {
            self.input |= 1 << client as u32;
        }
        if output {
            self.output |= 1 << client as u32;
        }
    }

    fn result(&self) -> Scan {
        use Client::*;
        // Dedicated clients often have no output stream until the other side speaks.
        // For general apps, a mic test, voice memo or playing a video alone is insufficient.
        for client in [
            Zoom, Teams, Webex, FaceTime, Slack, Discord, WhatsApp, Chrome, Edge, Firefox, Safari, Brave, Opera,
            Vivaldi, Arc, WebView,
        ] {
            let mask = 1 << client as u32;
            if self.input & mask != 0 && (client.dedicated() || self.output & mask != 0) {
                return Scan::Call(client);
            }
        }
        Scan::Quiet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(a.result(), Scan::Quiet);
        a.add("CHROME.EXE", false, true);
        assert_eq!(a.result(), Scan::Call(Client::Chrome));
    }

    #[test]
    fn dedicated_client_wins_and_known_mac_helpers_match() {
        let mut a = Activity::default();
        a.add("com.google.Chrome.helper.renderer", true, false);
        a.add("com.google.Chrome", false, true);
        assert_eq!(a.result(), Scan::Call(Client::Chrome));
        a.add("com.microsoft.teams2", true, false);
        assert_eq!(a.result(), Scan::Call(Client::Teams));
        a.add("Zoom.EXE", true, true);
        assert_eq!(a.result(), Scan::Call(Client::Zoom));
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
