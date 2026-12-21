import type { CSSProperties } from "react";
import { MEETING_SECONDS, spoken, stops } from "@/content/meeting";
import { t } from "@/lib/i18n";
import { shortcutLabel } from "@/lib/keys";
import { KeyCombo } from "./KeyCap";
import { MeetingScene } from "./MeetingScene";
import { MeetingStopArt } from "./MeetingStopArt";
import { OverlayDemo } from "./OverlayDemo";
import { SectionHeading } from "./SectionHeading";

/*
 * The page's signature (docs/landing.md › One meeting, start to finish): one
 * example meeting told along the overlay's session clock.
 *
 * It has two layouts over the same markup (index.css):
 * - static: four columns under a ruler whose marks sit where their times fall,
 *   with a line from each mark to its column;
 * - scroll-driven, where the browser can do it and the reader allows motion: the
 *   section stays on screen while the page scrolls, the clock runs along the
 *   ruler, and one stop at a time is shown over the call it happens in.
 */

// The leader lines are drawn in a 1000 × 48 box stretched over the ruler.
const BOX = 1000;
/** The gap between two columns of the static layout, in the same thousandths (index.css, `.stops`). */
const GAP = 24;
const percent = (seconds: number) => (seconds / MEETING_SECONDS) * 100;

/** Every ten minutes on the ruler. */
const TENS = [10, 20, 30, 40];

/*
 * The scroll-driven sequence. The stretch the section stays on screen for is
 * shared out between the stops; at each boundary one stop leaves and the next
 * arrives while the clock runs between their marks. All of it is in percent of
 * that stretch.
 */
/** How the stretch is shared: the stops that show more hold longer. */
const WEIGHT: Record<string, number> = { start: 0.8, ask: 1.05, screen: 1.35, end: 0.8 };
/** The clock runs from this far before a boundary to this far after it. */
const RUN = 2.4;
/** A stop's words leave in this much before the clock runs, and arrive in that much as it stops. */
const OUT = 0.5;
const IN = 0.9;
/** What changes at once still needs two ends. */
const AT_ONCE = 0.02;
/** While the first stop talks its session runs on a little: from here, to this many seconds. */
const TALK_FROM = 3;
const TALK_TO = 200;
/** How long after its stop arrives the overlay answers: you press the keys first. */
const ANSWER_AFTER: Record<string, number> = { ask: 3, screen: 10, end: 3 };
/** How long the keys take to go down and come back, around the answer. */
const PRESS = [2.4, 1.2] as const;
/** How long the box around the chart takes to draw. */
const DRAW = 8;
/** The words of an answer: the first waits this long, and each takes its turn. */
const FIRST_WORD = 0.5;
const WORD = 0.28;

const weights = stops.map((stop) => WEIGHT[stop.id] ?? 1);
const whole = weights.reduce((sum, weight) => sum + weight, 0);
/** Where each stop begins, and at the end where the last one ends (100). */
const bounds = weights.reduce<number[]>(
    (edges, weight) => [...edges, (edges.at(-1) ?? 0) + (100 * weight) / whole],
    [0],
);
const stopIndex = (id: string) => stops.findIndex((stop) => stop.id === id);
const pc = (value: number) => `${value.toFixed(2)}%`;

/** The rules that place every moving part on the scroll. Derived from the stops. */
function sequenceCss(): string {
    const pin = ".meeting .meeting-pin";
    const range = (from: number, to: number) =>
        `animation-range:contain ${pc(from)} contain ${pc(to)}`;
    const rules: string[] = [];

    // The clock holds at the time of each stop and runs between them.
    const holds = stops.map((stop, index) => {
        const from = index === 0 ? 0 : (bounds[index] ?? 0) + RUN;
        const to = index === stops.length - 1 ? 100 : (bounds[index + 1] ?? 100) - RUN;
        return index === 0
            ? `0%,${pc(TALK_FROM)}{--clock-t:${stop.seconds}}${pc(to)}{--clock-t:${TALK_TO}}`
            : `${pc(from)},${pc(to)}{--clock-t:${stop.seconds}}`;
    });
    rules.push(`@keyframes clock-run{${holds.join("")}}`);

    /** When the words of a stop are all there, and when they begin to leave. */
    const arrived = (index: number) => (index === 0 ? 0 : (bounds[index] ?? 0) + RUN);
    const leaves = (index: number) => (bounds[index + 1] ?? 100) - RUN - OUT;
    /** When the overlay of a stop shows what it shows. */
    const answersAt = (index: number) =>
        arrived(index) + (ANSWER_AFTER[stops[index]?.id ?? ""] ?? 0);

    stops.forEach((_, index) => {
        const from = bounds[index] ?? 0;
        const to = bounds[index + 1] ?? 100;
        const first = index === 0;
        const last = index === stops.length - 1;
        const answers = answersAt(index);
        // Positions in this stop's own share, as its keyframes count them.
        const own = (value: number) => pc(((value - from) / (to - from)) * 100);
        const hidden = "opacity:0;translate:0 10px";
        const shown = "opacity:1;translate:0 0";
        const gone = "opacity:0;translate:0 -10px";
        const words =
            (first
                ? `0%{${shown}}`
                : `0%,${own(arrived(index) - IN)}{${hidden}}${own(arrived(index))}{${shown}}`) +
            (last
                ? ""
                : `${own(leaves(index))}{${shown}}${own(leaves(index) + OUT)},100%{${gone}}`);
        // The overlay does not fade: in the app its state changes at once. It goes
        // back to listening when the clock runs on.
        const back = leaves(index) + OUT;
        const shows =
            (first ? "" : `0%,${own(answers)}{opacity:0}${own(answers + AT_ONCE)}{opacity:1}`) +
            (last ? "" : `${own(back)}{opacity:1}${own(back + AT_ONCE)},100%{opacity:0}`);
        // The slide is there as the words arrive, and stays in the window of the
        // call. What the last stop shows comes over that window.
        const scene = last
            ? `0%,${own(answers + 0.8)}{opacity:0;translate:0 22px}${own(answers + 2.4)}{opacity:1;translate:0 0}`
            : `0%,${own(arrived(index) - IN)}{opacity:0}${own(arrived(index) - IN + AT_ONCE)}{opacity:1}`;
        rules.push(
            `@keyframes stop-${index}{${words}}`,
            `@keyframes shows-${index}{${shows}}`,
            `@keyframes scene-${index}{${scene}}`,
            `${pin} .stop[data-at="${index}"] .stop-text{animation-name:stop-${index};${range(from, to)}}`,
            `${pin} .stop[data-at="${index}"] .stop-shows{animation-name:shows-${index};${range(from, to)}}`,
            `${pin} .scene-layer[data-at="${index}"]{animation-name:scene-${index};${range(from, to)}}`,
        );
        if (!first) {
            const word = (after: number) =>
                `contain calc(${pc(answers + FIRST_WORD + after)} + var(--i)*${pc(WORD)})`;
            rules.push(
                `${pin} [data-mark="${index}"]{${range(from + RUN - 1, from + RUN)}}`,
                `${pin} .stop[data-at="${index}"] .scrub .w{animation-range:${word(0)} ${word(0.8)}}`,
                `${pin} .stop[data-at="${index}"] .stop-text .key{${range(answers - PRESS[0], answers + PRESS[1])}}`,
                `${pin} [data-dim="${index}"]{${range(answers + 0.2, answers + 2)}}`,
                `${pin} [data-saved="${index}"]{${range(answers + 3.2, answers + 4.6)}}`,
                `${pin} [data-draw="${index}"],${pin} [data-draw="${index}"]::after{${range(answers - 1 - DRAW, answers - 1)}}`,
            );
        }
    });

    // The overlay is on the screen all along: between two answers it is listening.
    const listens = stops.slice(1).map((_, i) => {
        const from = leaves(i) + OUT;
        const answers = answersAt(i + 1);
        return `${pc(from)}{opacity:0}${pc(from + AT_ONCE)},${pc(answers)}{opacity:1}${pc(answers + AT_ONCE)}{opacity:0}`;
    });
    rules.push(
        `@keyframes listens{0%{opacity:0}${listens.join("")}100%{opacity:0}}`,
        `${pin} .scene-base{${range(0, 100)}}`,
    );

    // While the clock runs between two stops, what the session does meanwhile.
    const runs = stops.slice(1).map((_, i) => {
        const from = leaves(i) + OUT;
        const to = arrived(i + 1) - IN;
        return `${pc(from)}{opacity:0}${pc(from + OUT)},${pc(to - OUT)}{opacity:1}${pc(to)}{opacity:0}`;
    });
    rules.push(
        `@keyframes between{0%{opacity:0}${runs.join("")}100%{opacity:0}}`,
        `${pin} .clock-between{${range(0, 100)}}`,
    );

    // What is said on the call: its captions line, and the tile of who says it.
    spoken.forEach((line, index) => {
        const stop = stopIndex(line.stop);
        const from = bounds[stop] ?? 0;
        const span = (bounds[stop + 1] ?? 100) - from;
        const during = range(from + span * line.from, from + span * line.to);
        rules.push(`${pin} [data-line="${index}"],${pin} [data-talk="${index}"]{${during}}`);
    });
    return rules.join("");
}

export function MeetingClock() {
    const listening = t("site.overlay.listening", { keys: shortcutLabel("HOTKEY") });
    const clockStyle = { "--clock-end": String(MEETING_SECONDS) } as CSSProperties;
    return (
        <section
            id="meeting"
            aria-labelledby="meeting-title"
            className="section meeting border-t border-rule"
        >
            <style dangerouslySetInnerHTML={{ __html: sequenceCss() }} />
            <div className="meeting-pin">
                <div className="wrap">
                    <div className="meeting-head">
                        <SectionHeading id="meeting-title" text={t("site.meeting.title")} />
                        <p className="meeting-note">{t("site.meeting.body")}</p>
                    </div>

                    <div
                        className="clock"
                        role="img"
                        aria-label={t("site.meeting.ruler")}
                        style={clockStyle}
                    >
                        <div className="clock-ruler">
                            {TENS.map((minutes) => (
                                <span
                                    key={minutes}
                                    className="clock-ten"
                                    style={{ left: `${percent(minutes * 60)}%` }}
                                >
                                    {minutes}:00
                                </span>
                            ))}
                            <span className="clock-fill" />
                            {stops.map((stop, index) => (
                                <span
                                    key={stop.id}
                                    className="clock-mark"
                                    data-mark={index}
                                    style={{ left: `${percent(stop.seconds)}%` }}
                                />
                            ))}
                            <span className="clock-head" />
                        </div>
                        <svg
                            className="clock-leaders"
                            viewBox={`0 0 ${BOX} 48`}
                            preserveAspectRatio="none"
                            aria-hidden="true"
                        >
                            {stops.map((stop, index) => {
                                const from = percent(stop.seconds) * (BOX / 100);
                                const to = (index * (BOX + GAP)) / stops.length;
                                return (
                                    <path
                                        key={stop.id}
                                        d={`M${from.toFixed(1)} 0V24H${to.toFixed(1)}V48`}
                                        vectorEffect="non-scaling-stroke"
                                    />
                                );
                            })}
                        </svg>
                    </div>

                    <div className="meeting-body">
                        {/* The clock itself, large, which runs as the reader scrolls. */}
                        <p className="clock-big" aria-hidden="true" />
                        <p className="clock-between" aria-hidden="true">
                            {t("site.meeting.between")}
                        </p>
                        <MeetingScene shared={stopIndex("screen")} ended={stopIndex("end")} />
                        <div className="scene-base" aria-hidden="true">
                            <OverlayDemo
                                variant="compact"
                                status="recording"
                                label={t("site.overlay.status.recording")}
                                markdown={listening}
                                caption={t("site.meeting.caption", { time: "00:00" })}
                            />
                        </div>
                        <ol className="stops">
                            {stops.map((stop, index) => (
                                <li key={stop.id} className="stop" data-at={index}>
                                    <div className="stop-text">
                                        <p className="stop-time">{stop.time}</p>
                                        <KeyCombo shortcut={stop.shortcut} />
                                        <h3 className="stop-title">{t(stop.titleKey)}</h3>
                                        <p className="stop-body">{t(stop.bodyKey)}</p>
                                    </div>
                                    <div className="stop-shows">
                                        <p className="stop-from">{t(stop.fromKey)}</p>
                                        <MeetingStopArt id={stop.id} />
                                        <OverlayDemo
                                            variant="compact"
                                            status={stop.overlay.status}
                                            label={t(stop.overlay.labelKey)}
                                            markdown={
                                                stop.overlay.status === "recording"
                                                    ? listening
                                                    : t(stop.overlay.textKey)
                                            }
                                            caption={t("site.meeting.caption", {
                                                time: stop.time,
                                            })}
                                            stream={stop.overlay.status === "answer" && "scroll"}
                                        />
                                    </div>
                                </li>
                            ))}
                        </ol>
                    </div>
                </div>
            </div>
        </section>
    );
}
