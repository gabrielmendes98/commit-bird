/*
 * Every string the page shows. `t(key)` looks the key up in the English catalog
 * below and falls back to the key itself.
 *
 * Every claim here is bound by README.md › Copy: it must be true of the app as it
 * is today. The meeting, its people and its numbers are a made-up example, the
 * same one the mock server uses (rust/crates/mock/src/script.rs).
 */

const en: Record<string, string> = {
    "site.meta.title": "Meeting Copilot: answers and notes from your calls, on Windows and macOS",
    "site.meta.description":
        "Meeting Copilot listens to your call, keeps a live transcript, and answers your questions about the conversation or your screen in a small overlay. For Windows and macOS, with your own API key.",

    "site.brand.name": "Meeting Copilot",
    "site.brand.home": "Meeting Copilot, top of page",
    "site.nav.label": "Site",
    "site.nav.skip": "Skip to content",
    "site.nav.what": "What you get",
    "site.nav.meeting": "One meeting",
    "site.nav.outcomes": "Outcomes",
    "site.nav.setup": "Set up",
    "site.nav.where": "What goes where",
    "site.action.source": "Get the app",
    "site.action.windows": "Windows",
    "site.action.mac": "macOS",
    "site.action.build.windows": "Build it on Windows",
    "site.action.build.mac": "Build it on macOS",
    "site.action.download": "Download for Windows",
    "site.action.github": "GitHub",

    "site.hero.title.1": "Answers from your meeting,",
    "site.hero.title.2": "while it’s still going.",
    "site.hero.press.mac": "Cmd + Enter on a Mac",
    "site.hero.body":
        "Ask about what was said or what’s on your screen. Meeting Copilot answers in a small overlay above your call.",
    "site.hero.secondary": "See it in a meeting",
    "site.hero.facts.systems": "Windows and macOS",
    "site.hero.facts.key": "Your own API key",
    "site.hero.facts.account": "No account",
    "site.hero.stage.label": "Example: the overlay answering a question during a call",
    "site.hero.answer":
        "**Elena** is checking the new terms with Legal. **Daniel** will send the help article drafts by **Friday**.",
    "site.cinema.play": "Play demo",
    "site.cinema.replay": "Replay",
    "site.cinema.start": "Replay from the start",
    "site.cinema.pause": "Pause",
    "site.cinema.resume": "Resume",
    "site.cinema.position": "Demo position",
    "site.cinema.shortcut": "Replay the {keys} shortcut",
    "site.cinema.listening": "Listening",
    "site.cinema.thread": "Example of an answer from the conversation",
    "site.cinema.question": "Who’s checking",
    "site.cinema.emphasis": "guest addresses?",
    "site.cinema.response": "**Sofia** is handling address verification. She needs **two days**.",
    "site.cinema.recap": "Example of a saved meeting with follow-ups",
    "site.cinema.saved": "Saved meeting",
    "site.cinema.briefing": "Briefing",
    "site.cinema.terms": "Check the new terms with Legal.",
    "site.cinema.drafts": "Send the help article drafts.",
    "site.cinema.friday": "Friday",
    "site.call.title": "Weekly product sync",
    "site.call.people": "6 people",
    "site.call.you": "You",
    "site.call.slide.review": "Launch review",
    "site.call.slide.mobile": "Mobile",
    "site.call.slide.checkout": "checkout",
    "site.call.slide.guest": "Guest checkout",
    "site.call.slide.address": "Address verification",
    "site.call.caption.name": "Marcus",
    "site.call.caption.text": "What else is open before launch?",

    "site.overlay.status.idle": "Ready",
    "site.overlay.status.recording": "Recording",
    "site.overlay.label.ask": "Ask AI",
    "site.overlay.label.reply": "Reply",
    "site.overlay.chip.record": "Record",
    "site.overlay.chip.ask": "Ask AI",
    "site.overlay.chip.improve": "Improve",
    "site.overlay.chip.screenshot": "Screenshot",
    "site.overlay.chip.fullScreenshot": "Full screenshot",
    "site.overlay.chip.toggle": "Show/hide",
    "site.overlay.composer": "Ask anything about your screen…",
    "site.overlay.screen": "▧ Screen",
    "site.overlay.mode": "General",
    "site.overlay.listen": "Listen",
    "site.overlay.pause": "Pause audio",
    "site.overlay.history": "History",
    "site.overlay.listening": "Listening… Press {keys} to end the session.",
    "site.overlay.stopped": "Recording stopped. Your copilot is ready when you are.",

    "site.what.title": "What you get",
    "site.product.examples": "Example meetings in the Windows app",
    "site.product.try": "Try moving, dimming or hiding the overlay",
    "site.product.workspace": "Explore saved meetings, transcripts and modes",
    "site.product.gallery": "Windows app gallery",
    "site.product.glance": "Glance",
    "site.product.live": "Meeting",
    "site.product.briefing": "Briefing",
    "site.product.followup": "Follow-up",
    "site.product.board": "Action board",
    "site.product.transcript": "Transcript",
    "site.gallery.zoom": "Enlarge the selected screenshot detail",
    "site.gallery.glance.lead": "Answers above",
    "site.gallery.glance.accent": "your call.",
    "site.gallery.glance.alt":
        "The floating Glance overlay shows a live answer, with Shorten, Save and a field for a follow-up question.",
    "site.gallery.glance.context": "Can we still ship on Friday?",
    "site.gallery.glance.detail":
        "Let’s keep Friday as the target. Priya will test the payment fix on Thursday. If retries no longer cause duplicate charges, we can ship.",
    "site.gallery.live.lead": "Ask about",
    "site.gallery.live.accent": "the conversation.",
    "site.gallery.live.alt":
        "The meeting window shows two questions and answers about launching the new checkout.",
    "site.gallery.live.context": "What did we decide about the rollout?",
    "site.gallery.live.detail":
        "Start with 10% of customers on Thursday. Maya will watch checkout errors and report back on Friday.",
    "site.gallery.briefing.lead": "Revisit",
    "site.gallery.briefing.accent": "the decisions.",
    "site.gallery.briefing.alt":
        "The saved checkout review has a summary, decisions with timestamps and three tasks with owners.",
    "site.gallery.briefing.context": "Decisions",
    "site.gallery.briefing.detail":
        "Keep the first rollout to 10% of customers. Roll back if checkout errors exceed 1%.",
    "site.gallery.followup.lead": "Leave with",
    "site.gallery.followup.accent": "a draft.",
    "site.gallery.followup.alt":
        "The follow-up view shows the selected action items alongside a draft email.",
    "site.gallery.followup.context": "Checkout rollout and next steps",
    "site.gallery.followup.detail":
        "We’ll roll out the new checkout to 10% of customers on Thursday. If errors go above 1%, we’ll roll back.",
    "site.features.lead": "After",
    "site.features.accent": "the call.",
    "site.features.briefing.body": "See what the team decided and what still needs doing.",
    "site.features.briefing.alt":
        "A 10% rollout and a 1% error limit, followed by a checklist for support, alerts and reporting.",
    "site.features.board.body":
        "Check each task, its owner and its due date before drafting tickets.",
    "site.features.board.alt":
        "Three selected tasks cover the rollout plan, error alerts and the checkout error report.",
    "site.features.owners":
        "You own the plan for December 16, Leo owns alerts for December 17 and Maya owns the report for December 18.",
    "site.features.followup.body": "Review the draft, shorten it or copy it into your email.",
    "site.features.followup.alt":
        "The checkout rollout email lists the launch conditions, owners and deadlines, with Shorten and Copy email controls.",
    "site.trail.lead": "Follow",
    "site.trail.accent": "one decision.",
    "site.trail.email": "Email draft",
    "site.trail.rollout": "Rollout",
    "site.trail.rollout.transcript.source": "Maya · 04:18",
    "site.trail.rollout.transcript":
        "Let’s start on Thursday with just ten percent of customers. We can decide on Friday if we’re ready to expand.",
    "site.trail.rollout.briefing.source": "Decisions · 04:18",
    "site.trail.rollout.briefing": "Keep the first rollout to 10% of customers.",
    "site.trail.rollout.followup":
        "We’ll roll out the new checkout to 10% of customers on Thursday.",
    "site.trail.rollback": "Rollback",
    "site.trail.rollback.transcript.source": "Leo · 09:42",
    "site.trail.rollback.transcript":
        "If more than one percent of checkouts fail, we’ll switch everyone back to the previous version.",
    "site.trail.rollback.briefing.source": "Decisions · 09:42",
    "site.trail.rollback.briefing": "Roll back if checkout errors exceed 1%.",
    "site.trail.rollback.followup": "If errors go above 1%, we’ll roll back.",
    "site.trail.alerts": "Alerts",
    "site.trail.alerts.transcript.source": "Leo · 17:35",
    "site.trail.alerts.transcript":
        "I’ll have the checkout alerts running before we go live on Thursday.",
    "site.trail.alerts.briefing.source": "Leo · Thu, Dec 17",
    "site.trail.alerts.briefing": "Set up checkout error alerts.",
    "site.trail.alerts.followup": "Leo will set up checkout alerts by Thursday.",
    "site.what.overlay.title": "An overlay that stays out of your way",
    "site.what.overlay.body":
        "It sits on top of your call, your slides or your editor. Move it, dim it or hide it without reaching for the mouse.",
    "site.what.overlay.move": "Move it",
    "site.what.overlay.dim": "Dim it",
    "site.what.overlay.hide": "Hide it",
    "site.what.overlay.sample":
        "Launch stays on **March 14**. Revisit it on Monday if iOS is still blocked.",
    "site.what.overlay.caption": "Example: the overlay over a page of notes",
    "site.what.doc.title": "Launch plan",
    "site.what.doc.sub": "Notes from the weekly product sync",
    "site.what.doc.launch": "Launch",
    "site.what.doc.launch.value": "March 14",
    "site.what.doc.ios": "iOS",
    "site.what.doc.ios.value": "A week behind: Apple Pay certificate",
    "site.what.doc.next": "Next check",
    "site.what.doc.next.value": "Monday",
    "site.what.doc.owner": "Owner",
    "site.what.doc.owner.value": "Marcus",
    "site.what.doc.plan": "Payments",
    "site.what.doc.plan.android": "Android",
    "site.what.doc.plan.ios": "iOS",
    "site.what.doc.plan.ready": "Done",
    "site.what.doc.plan.blocked": "Blocked",
    "site.what.tour": "More of the app: choose one to see it",
    "site.what.demo.hint":
        "Try it here. In the app, these are the keys. On a Mac, Ctrl is Cmd and Alt is Option.",
    "site.what.demo.left": "Left",
    "site.what.demo.middle": "Middle",
    "site.what.demo.right": "Right",
    "site.what.demo.100": "100%",
    "site.what.demo.60": "60%",
    "site.what.demo.30": "30%",
    "site.what.demo.shown": "Shown",
    "site.what.demo.hidden": "Hidden",
    "site.what.modes.title": "A mode for each kind of meeting",
    "site.what.modes.body":
        "{count} built-in modes, or write your own instructions. Add the files it should know about: PDF, Word, PowerPoint or text.",
    "site.what.modes.alt":
        "The Release review mode has custom instructions and a launch plan attached.",
    "site.what.transcript.title": "A live transcript of the call",
    "site.what.transcript.body":
        "It hears what your computer plays, your microphone, or both, and writes it down as the meeting goes. Copy it whenever you like.",
    "site.what.transcript.alt":
        "A live transcript shows the opening conversation and a timestamp beside each entry.",
    "site.what.history.title": "Every meeting, kept locally",
    "site.what.history.body":
        "When a session ends, the transcript is saved and notes are written from it. Search your meetings, ask about an old one, or copy one as Markdown.",
    "site.what.history.alt":
        "Saved meetings shows a search field and a 42-minute product sync with its recap ready.",

    "site.meeting.title": "One meeting, start to finish",
    "site.meeting.body":
        "An example: a 42-minute product sync. Four key presses, and what the overlay shows after each. On a Mac, Ctrl is Cmd and Alt is Option.",
    "site.meeting.ruler": "The session clock, from 00:00 to 42:10",
    "site.meeting.start.title": "You start a session",
    "site.meeting.start.body": "It listens to what your computer plays and starts the transcript.",
    "site.meeting.ask.title": "“Is the launch date at risk?”",
    "site.meeting.ask.body": "Someone asks. You press the keys, and it answers from what was said.",
    "site.meeting.ask.answer":
        "**Not yet.** Marcus said there are about eight days of buffer before code freeze.",
    "site.meeting.screen.title": "A chart comes up on screen",
    "site.meeting.screen.body": "You drag a box around it. It answers from the picture.",
    "site.meeting.screen.answer":
        "Conversion is **2.8%** and has been flat for six weeks. The biggest drop is at the payment step.",
    "site.meeting.end.title": "You end the session",
    "site.meeting.end.body": "Find the transcript and notes under Saved meetings.",
    "site.meeting.between": "The session goes on, and it keeps listening.",
    "site.meeting.start.from": "Hears",
    "site.meeting.ask.from": "Draws on",
    "site.meeting.screen.from": "Reads",
    "site.meeting.end.from": "Saves",
    "site.meeting.end.saved": "Weekly product sync",
    "site.meeting.end.savedMeta": "42 min · Notes",
    "site.meeting.caption": "Example: the overlay at {time}",

    "site.scene.said.launch": "Let’s start with the March 14 launch.",
    "site.scene.said.buffer": "We have about eight days of buffer before code freeze.",
    "site.scene.said.risk": "Is the launch date at risk?",
    "site.scene.said.share": "Let me share the checkout numbers.",
    "site.scene.said.close": "Good. That is all for today.",
    "site.scene.share.by": "Sofia is presenting",
    "site.scene.share.title": "Checkout conversion",
    "site.scene.share.figure": "2.8%",
    "site.scene.share.note": "Flat for six weeks",
    "site.scene.share.cart": "Cart",
    "site.scene.share.details": "Details",
    "site.scene.share.payment": "Payment",
    "site.scene.share.paid": "Paid",

    "site.setup.title": "Set up in three steps",
    "site.setup.get.title": "Get the app",
    "site.setup.get.source":
        "Build it from source on Windows 10 or 11, or on macOS 13 or later. The steps are on GitHub.",
    "site.setup.get.download":
        "Download it and run it on Windows 10 or 11. On macOS 13 or later, build it from source.",
    "site.setup.get.commands": "The commands that build and start the app, on Windows and on macOS",
    "site.setup.get.file": "MeetingCopilot.exe",
    "site.setup.get.foot.source": "Steps",
    "site.setup.get.foot.download": "Get it",
    "site.setup.get.shell": "Terminal",
    "site.setup.key.title": "Paste your API key",
    "site.setup.key.body":
        "In Settings, paste a key from OpenAI. For transcription, use the same key or one from Groq.",
    "site.setup.key.kept": "Kept",
    "site.setup.key.place": "in Credential Manager, or encrypted on a Mac",
    "site.setup.start.title": "Start a session",
    "site.setup.start.body":
        "Join your call in any call app, then start a session. On a Mac, press Cmd for Ctrl, and allow recording when macOS asks.",
    "site.setup.start.ask": "Ask",
    "site.setup.start.overlay": "Example: the overlay when a session starts",

    "site.where.title": "What goes where",
    "site.where.body":
        "No account, and no server of its own. Meeting Copilot talks only to the AI provider whose key you entered.",
    "site.where.stays.title": "Stays on your computer",
    "site.where.stays.history": "Transcripts and meeting notes",
    "site.where.stays.documents": "Your documents and modes",
    "site.where.stays.settings": "Your settings",
    "site.where.stays.key": "Your API key: in Credential Manager, or encrypted on a Mac",
    "site.where.goes.title": "Goes to the AI provider you choose",
    "site.where.goes.audio": "Short clips of the call’s audio",
    "site.where.goes.question":
        "Your question, with the transcript and the documents your mode uses",
    "site.where.goes.screenshot": "A screenshot, only when you ask about your screen",
    "site.where.goes.notes": "The transcript, when a session ends",
    "site.where.back.title": "The provider sends back",
    "site.where.provider.title": "The AI provider you choose",
    "site.where.provider.openai": "OpenAI",
    "site.where.provider.openai.does": "Answers, meeting notes and the transcript",
    "site.where.provider.groq": "Groq",
    "site.where.provider.groq.does": "The transcript only, if you choose it",
    "site.where.provider.cursor": "Cursor",
    "site.where.provider.cursor.does": "Answers and meeting notes, on a Mac only",
    "site.where.back.to": "Comes back as:",
    "site.where.back.audio": "The words that were said",
    "site.where.back.question": "An answer",
    "site.where.back.screenshot": "An answer about the picture",
    "site.where.back.notes": "Meeting notes",

    "site.closing.title": "Try it on your next call.",
    "site.closing.keys": "starts or ends a session.",
    "site.closing.mac": "On a Mac, press Cmd for Ctrl.",

    "site.footer.label": "Footer",
    "site.footer.line": "Answers and notes from your calls, on Windows and macOS.",
    "site.footer.page": "On this page",
    "site.footer.get": "Get it",
    "site.footer.need": "What it needs",
    "site.footer.need.windows": "Windows 10 or 11",
    "site.footer.need.mac": "or macOS 13 or later",
    "site.footer.need.key": "An OpenAI API key",
    "site.footer.need.call": "A call, in any call app",
    "site.footer.consent":
        "Transcribing a call can need the consent of the people on it. Tell them when your law or your workplace asks you to.",
    "site.footer.examples":
        "The meeting, names and numbers on this page are made-up examples. The pictures show the Windows app.",
    "site.footer.privacy": "Privacy",
    "site.footer.terms": "Terms",
};

export function t(key: string, vars?: Record<string, string | number>): string {
    const source = en[key] ?? key;
    if (!vars) return source;
    return source.replace(/\{(\w+)\}/g, (match, name: string) =>
        name in vars ? String(vars[name]) : match,
    );
}
