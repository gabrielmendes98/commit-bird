import type { ShortcutName } from "@/lib/keys";

/*
 * The example meeting the page tells along the session clock
 * (docs/landing.md › One meeting, start to finish). The times are fixed strings,
 * so the built page does not depend on the machine that builds it.
 */

/** The overlay states the page shows; the app's own status names. */
export type OverlayStatus = "idle" | "recording" | "answer";

export interface MeetingStop {
    id: string;
    /** The session clock at this stop, as the overlay writes it. */
    time: string;
    seconds: number;
    shortcut: ShortcutName;
    titleKey: string;
    bodyKey: string;
    overlay: {
        status: OverlayStatus;
        /** The status pill's text. */
        labelKey: string;
        /** A catalog key whose text is Markdown. */
        textKey: string;
    };
    /** What the stop draws on or leaves behind, as a word; MeetingStopArt draws it. */
    fromKey: string;
}

export const MEETING_SECONDS = 42 * 60 + 10;

export const stops: readonly MeetingStop[] = [
    {
        id: "start",
        time: "00:00",
        seconds: 0,
        shortcut: "HOTKEY",
        titleKey: "site.meeting.start.title",
        bodyKey: "site.meeting.start.body",
        overlay: {
            status: "recording",
            labelKey: "site.overlay.status.recording",
            textKey: "site.overlay.listening",
        },
        fromKey: "site.meeting.start.from",
    },
    {
        id: "ask",
        time: "07:42",
        seconds: 7 * 60 + 42,
        shortcut: "SCREEN_ASSIST_HOTKEY",
        titleKey: "site.meeting.ask.title",
        bodyKey: "site.meeting.ask.body",
        overlay: {
            status: "answer",
            labelKey: "site.overlay.label.ask",
            textKey: "site.meeting.ask.answer",
        },
        fromKey: "site.meeting.ask.from",
    },
    {
        id: "screen",
        time: "19:05",
        seconds: 19 * 60 + 5,
        shortcut: "SCREENSHOT_HOTKEY",
        titleKey: "site.meeting.screen.title",
        bodyKey: "site.meeting.screen.body",
        overlay: {
            status: "answer",
            labelKey: "site.overlay.label.reply",
            textKey: "site.meeting.screen.answer",
        },
        fromKey: "site.meeting.screen.from",
    },
    {
        id: "end",
        time: "42:10",
        seconds: MEETING_SECONDS,
        shortcut: "HOTKEY",
        titleKey: "site.meeting.end.title",
        bodyKey: "site.meeting.end.body",
        overlay: {
            status: "idle",
            labelKey: "site.overlay.status.idle",
            textKey: "site.overlay.stopped",
        },
        fromKey: "site.meeting.end.from",
    },
];

/**
 * What is said on the call, for its captions line in the scroll-driven scene.
 * `from` and `to` are fractions of the stop's stretch of the scroll.
 */
export interface SpokenLine {
    /** Who says it: an index into `people`. */
    who: number;
    textKey: string;
    /** The stop it is said during. */
    stop: string;
    from: number;
    to: number;
}

// The second line is the one the overlay's answer at 07:42 is drawn from.
export const spoken: readonly SpokenLine[] = [
    { who: 0, textKey: "site.scene.said.launch", stop: "start", from: 0.1, to: 0.46 },
    { who: 1, textKey: "site.scene.said.buffer", stop: "start", from: 0.46, to: 0.86 },
    { who: 3, textKey: "site.scene.said.risk", stop: "ask", from: 0.06, to: 0.86 },
    { who: 2, textKey: "site.scene.said.share", stop: "ask", from: 0.89, to: 1.04 },
    { who: 0, textKey: "site.scene.said.close", stop: "screen", from: 0.9, to: 1.03 },
];

/** The people in the example call, as the mock's script names them. */
export const people: readonly string[] = ["Priya", "Marcus", "Sofia", "Elena", "Daniel"];
