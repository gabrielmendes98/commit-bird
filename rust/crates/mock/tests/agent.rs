//! The client of the agent services (`commit_bird_ai::meeting_agent`) against the mock of both.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use commit_bird_ai::meeting_agent::{AgentError, AgentStatus, Cause, Invitation, MeetingAgent, MeetingLink, News, Outcome, Pace, follow, meeting_agent};
use commit_bird_core::workbench::agent_runs::AgentService::{self, Skribby, Vexa};
use commit_bird_mock::MockConfig;
use serde_json::Value;

const KEY: &str = "agent-test-key";
const NOTICE: &str = "Notes for Nina: this meeting is being transcribed with Commit Bird.";

async fn start() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let config = MockConfig { agent_step: Duration::from_millis(60), ..MockConfig::default() };
    tokio::spawn(commit_bird_mock::serve(listener, config, std::future::pending()));
    format!("http://{address}")
}

fn client(base: &str, service: AgentService, key: &str) -> Arc<dyn MeetingAgent> {
    meeting_agent(service, &format!("{base}/{}", service.id()), "groq/whisper-large-v3-turbo", key).unwrap()
}

fn invitation(link: &str) -> Invitation {
    Invitation { link: MeetingLink::parse(link).unwrap(), name: "Notes for Nina · Commit Bird".into(), notice: NOTICE.into() }
}

fn pace() -> Pace {
    Pace { look: Duration::from_millis(25), longest: Duration::from_millis(100), give_up: Duration::from_secs(5) }
}

async fn runs(base: &str) -> Vec<Value> {
    reqwest::get(format!("{base}/__agents")).await.unwrap().json().await.unwrap()
}

/// Sends an agent to the meeting with this script and follows it to its end.
async fn held(base: &str, service: AgentService, script: &str) -> (String, Result<Outcome, AgentError>, Vec<News>) {
    let agent = client(base, service, KEY);
    let run = agent.send(&invitation(&format!("https://meet.google.com/abc-{script}-run"))).await.unwrap();
    let news = Arc::new(Mutex::new(Vec::new()));
    let heard = news.clone();
    let outcome = tokio::time::timeout(Duration::from_secs(20), follow(agent, &run, pace(), move |n| heard.lock().unwrap().push(n))).await.expect("the run ends");
    let news = news.lock().unwrap().clone();
    (run, outcome, news)
}

fn statuses(news: &[News]) -> Vec<AgentStatus> {
    news.iter().filter_map(|n| if let News::Status(s) = n { Some(s.clone()) } else { None }).collect()
}

#[tokio::test]
async fn a_meeting_is_joined_heard_and_forgotten_at_both_services() {
    let base = start().await;
    for service in AgentService::ALL {
        let (run, outcome, news) = held(&base, service, "good").await;
        let outcome = outcome.unwrap();
        assert_eq!(outcome.status, AgentStatus::Ended);
        use AgentStatus::*;
        assert_eq!(statuses(&news), [Joining, Waiting, InMeeting, Finishing, Ended], "{service:?}");
        let speakers: Vec<_> = outcome.lines.iter().map(|l| l.speaker.as_deref()).collect();
        let third = (service == Skribby).then_some("Ana");
        assert_eq!(speakers, [Some("Priya Shah"), Some("Bob Lima"), third, Some("Priya Shah")], "{service:?}");
        assert_eq!((outcome.lines[1].start_ms, outcome.lines[2].start_ms), (14_500, 27_250));
        assert!(outcome.lines[0].text.starts_with("Good morning. The login page"));
        // Lines came while people spoke, and not only at the end.
        let first = news.iter().position(|n| matches!(n, News::Lines(_))).unwrap();
        assert!(news[first..].contains(&News::Status(Finishing)), "{service:?}");

        let agent = client(&base, service, KEY);
        agent.forget(&run).await.unwrap();
        assert!(runs(&base).await.iter().any(|r| r["id"] == run.as_str() && r["deleted"] == true));
        assert_eq!(agent.look(&run).await.unwrap_err().cause, Cause::Gone);
    }
}

#[tokio::test]
async fn the_agent_has_a_name_and_says_what_it_does() {
    let base = start().await;
    let (agent, link) = (client(&base, Skribby, KEY), "https://teams.microsoft.com/l/meetup-join/19%3ameeting_NzY%40thread.v2/0?context=%7b%22Tid%22%3a%22x%22%7d&utm=1");
    agent.send(&invitation(link)).await.unwrap();
    let asked = runs(&base).await[0]["asked"].clone();
    assert_eq!((&asked["service"], &asked["bot_name"], &asked["initial_chat_message"]), (&"teams".into(), &"Notes for Nina · Commit Bird".into(), &NOTICE.into()));
    assert!(asked["meeting_url"].as_str().unwrap().contains("context=") && !asked["meeting_url"].as_str().unwrap().contains("utm"));
    assert!(asked.get("webhook_url").is_none());
    let agent = client(&base, Vexa, KEY);
    for (link, platform, id, passcode, host) in [
        (link, "teams", "19:meeting_NzY@thread.v2", None, None),
        ("https://teams.live.com/meet/9312345678901?p=Se3cret", "teams", "9312345678901", Some("Se3cret"), Some("teams.live.com")),
        ("https://acme.zoom.us/j/81234567890?pwd=abc.1", "zoom", "81234567890", Some("abc.1"), None),
        ("https://meet.google.com/abc-good-run?authuser=1", "google_meet", "abc-good-run", None, None),
    ] {
        let run = agent.send(&invitation(link)).await.unwrap();
        assert_eq!(run, format!("{platform}/{id}"));
        let asked = runs(&base).await.last().unwrap()["asked"].clone();
        assert_eq!((asked["platform"].as_str(), asked["native_meeting_id"].as_str(), asked["passcode"].as_str(), asked["teams_base_host"].as_str()), (Some(platform), Some(id), passcode, host));
        // The id of a Teams meeting has characters that mean something in an address.
        assert!(matches!(agent.look(&run).await.unwrap().status, AgentStatus::Joining | AgentStatus::Waiting));
    }
}

#[tokio::test]
async fn a_refusal_is_a_normal_end_and_says_why() {
    let base = start().await;
    for (script, skribby, vexa) in [
        ("deny", "The meeting declined the agent.", "The meeting declined the agent."),
        ("late", "Nobody let the agent in.", "Nobody let the agent in."),
        ("auth", "This meeting only lets people in who are signed in.", "This meeting only lets people in who are signed in."),
    ] {
        for (service, text) in [(Skribby, skribby), (Vexa, vexa)] {
            let (_, outcome, _) = held(&base, service, script).await;
            assert_eq!(outcome.unwrap(), Outcome { status: AgentStatus::Refused(text.into()), lines: vec![] }, "{service:?} {script}");
        }
    }
    // Skribby tries again by itself, so it has to say this for a while. Then the agent is called back:
    // it would stay at the door, and nothing could be deleted.
    let (run, outcome, _) = held(&base, Skribby, "bots").await;
    assert_eq!(outcome.unwrap().status, AgentStatus::Refused("The meeting does not let automated participants in.".into()));
    assert!(runs(&base).await.iter().any(|r| r["id"] == run.as_str() && r["looks"].as_u64() >= Some(6) && r["calledBack"] == true && r["status"] == "not_admitted"));
}

#[tokio::test]
async fn problems_of_a_service_are_waited_for_or_said() {
    let base = start().await;
    for service in AgentService::ALL {
        let (_, outcome, news) = held(&base, service, "busy").await;
        assert_eq!(outcome.unwrap().lines.len(), 4, "{service:?}");
        let trouble: Vec<_> = news.iter().filter(|n| matches!(n, News::Trouble(_))).collect();
        assert_eq!(trouble, [&News::Trouble(Some(format!("{} has a problem right now.", service.label()))), &News::Trouble(None)]);
        let (_, outcome, _) = held(&base, service, "fail").await;
        let outcome = outcome.unwrap();
        // What was heard before is not lost.
        assert!(matches!(outcome.status, AgentStatus::Failed(_)) && outcome.lines.len() == 1, "{service:?} {outcome:?}");
        // A status that is in no document is no reason to stop without a word, and it is not repeated.
        let (_, outcome, _) = held(&base, service, "odds").await;
        let AgentStatus::Failed(text) = outcome.unwrap().status else { panic!("{service:?}") };
        assert!(text.contains("does not know") && !text.contains("sleepwalking"));
        let (_, outcome, _) = held(&base, service, "none").await;
        assert_eq!(outcome.unwrap(), Outcome { status: AgentStatus::Ended, lines: vec![] });

        let refused = client(&base, service, "wrong").send(&invitation("https://meet.google.com/abc-good-run")).await.unwrap_err();
        assert_eq!((refused.cause, refused.text.contains("Check it in Settings")), (Cause::Key, true));
        let full = client(&base, service, KEY).send(&invitation("https://meet.google.com/abc-full-run")).await.unwrap_err();
        assert!(full.text.contains("number of agents"), "{full}");
        assert_eq!(client(&base, service, KEY).look("teams/nothing").await.unwrap_err().cause, Cause::Gone);
    }
    // An address where nothing answers, and one that a key must not go to.
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let error = client(&format!("http://{nobody}"), Skribby, KEY).look("x").await.unwrap_err();
    assert_eq!((error.cause, error.text.as_str()), (Cause::Later, "Skribby cannot be reached."));
    assert!(meeting_agent(Skribby, "http://example.com", "a/b", KEY).is_err());
}

#[tokio::test]
async fn it_comes_back_when_it_is_called() {
    let base = start().await;
    for service in AgentService::ALL {
        let agent = client(&base, service, KEY);
        for (script, lines) in [("long", 2), ("wait", 0)] {
            let run = agent.send(&invitation(&format!("https://meet.google.com/abc-{script}-run"))).await.unwrap();
            assert!(agent.forget(&run).await.is_err(), "it is still there");
            let following = tokio::spawn({
                let (agent, run) = (agent.clone(), run.clone());
                async move { follow(agent, &run, pace(), |_| {}).await }
            });
            tokio::time::sleep(Duration::from_millis(250)).await;
            assert!(!following.is_finished());
            agent.leave(&run).await.unwrap();
            let outcome = tokio::time::timeout(Duration::from_secs(10), following).await.unwrap().unwrap().unwrap();
            let end = if service == Vexa && script == "wait" { matches!(outcome.status, AgentStatus::Failed(_)) } else { outcome.status == AgentStatus::Ended };
            assert!(end && outcome.lines.len() == lines, "{service:?} {script} {outcome:?}");
        }
    }
}

#[tokio::test]
async fn a_cut_connection_is_opened_again_and_no_line_is_there_twice() {
    let base = start().await;
    let (run, outcome, news) = held(&base, Skribby, "cuts").await;
    assert_eq!(outcome.unwrap().lines.len(), 4);
    assert!(runs(&base).await.iter().any(|r| r["id"] == run.as_str() && r["connections"].as_u64() >= Some(2)));
    for lines in news.iter().filter_map(|n| if let News::Lines(l) = n { Some(l) } else { None }) {
        let mut starts: Vec<i64> = lines.iter().map(|l| l.start_ms).collect();
        starts.dedup();
        assert_eq!(starts.len(), lines.len(), "{lines:?}");
        // Nothing of the chat is a line.
        assert!(lines.iter().all(|l| l.speaker.as_deref() != Some("Mallory")));
    }
}

#[tokio::test]
async fn no_key_link_or_passcode_is_in_an_error_or_a_debug_output() {
    let base = start().await;
    let invitation = invitation("https://acme.zoom.us/j/81234567890?pwd=Pa55code");
    let said = format!("{invitation:?} {:?}", client(&base, Vexa, "wrong").send(&invitation).await.unwrap_err());
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let said = format!("{said} {:?}", client(&format!("http://{nobody}"), Skribby, "Se3cret").send(&invitation).await.unwrap_err());
    for secret in ["Pa55code", "81234567890", "acme", "Se3cret", "127.0.0.1"] {
        assert!(!said.contains(secret), "{secret} in {said}");
    }
    let log: String = reqwest::get(format!("{base}/__requests")).await.unwrap().text().await.unwrap();
    assert!(!log.contains("Pa55code"));
}

#[test]
fn only_links_of_meetings_are_taken() {
    for good in [
        "https://meet.google.com/abc-defg-hij",
        " meet.google.com/abc-defg-hij ",
        "https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0?context=%7b%7d",
        "https://teams.live.com/meet/9312345678901?p=abc",
        "https://us02web.zoom.us/j/81234567890?pwd=abc",
        "https://acme.zoom.us/j/81234567890",
    ] {
        assert!(MeetingLink::parse(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "http://meet.google.com/abc-defg-hij",
        "https://meet.google.com/",
        "https://meet.google.com/lookup/abc",
        "https://meet.google.com/abc-defg-hij/more",
        "https://meet.google.com.evil.com/abc-defg-hij",
        "https://evil.com/meet.google.com/abc-defg-hij",
        "https://user@meet.google.com/abc-defg-hij",
        "https://meet.google.com:8443/abc-defg-hij",
        "https://meet.google.com/abc-defg-hij\nhttps://x",
        "https://teams.microsoft.com/l/channel/19%3aabc/x",
        "https://teams.microsoft.com/l/meetup-join/..%2f..%2fx/0",
        "https://teams.live.com/meet/abc",
        "https://zoom.us.evil.com/j/81234567890",
        "https://evilzoom.us/j/81234567890",
        "https://acme.zoom.us/wc/81234567890/join",
        "https://acme.zoom.us/j/81234567890abc",
        "file:///c:/windows",
        "javascript:alert(1)",
    ] {
        assert!(MeetingLink::parse(bad).is_err(), "{bad}");
    }
    assert!(MeetingLink::parse(&format!("https://acme.zoom.us/j/81234567890?pwd={}", "x".repeat(2_000))).is_err());
}
