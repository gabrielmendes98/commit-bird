import type { ReactNode } from "react";
import { people, stops } from "@/content/meeting";
import { t } from "@/lib/i18n";
import { shortcutLabel } from "@/lib/keys";
import { renderMarkdown } from "@/lib/markdown";
import { Icon } from "./Icon";
import { KeyCombo } from "./KeyCap";
import { Kite } from "./Kite";
import { SoundWave } from "./SoundWave";

const ASK = "SCREEN_ASSIST_HOTKEY";
const marcus = t("site.call.caption.name");
const question = t("site.call.caption.text");

/** The final frame is the document. Playback only enhances it after the page loads. */
function Player({
    scene,
    label,
    children,
}: {
    scene: "spotlight" | "thread" | "briefing";
    label: string;
    children: ReactNode;
}) {
    const thread = scene === "thread";
    return (
        <figure
            id={thread ? "gold-thread" : scene}
            className={`cinema ${scene}`}
            data-scene={scene}
            aria-label={label}
        >
            <div className="film">
                {children}
                <button
                    type="button"
                    disabled
                    className="shortcut"
                    aria-label={t("site.cinema.shortcut", { keys: shortcutLabel(ASK) })}
                >
                    <KeyCombo shortcut={ASK} />
                </button>
                {thread && <Answer thread />}
            </div>
            {!thread && (
                <div className="transport" hidden>
                    <button
                        className="play"
                        type="button"
                        data-play={t("site.cinema.play")}
                        data-pause={t("site.cinema.pause")}
                        data-resume={t("site.cinema.resume")}
                        data-replay={t("site.cinema.replay")}
                    >
                        <span className="playdot" aria-hidden="true">
                            <svg viewBox="0 0 24 24">
                                <path
                                    className="triangle"
                                    d="M7 4.8 Q7 3.1 8.6 4L21 11Q22.6 12 21 13L8.6 20Q7 20.9 7 19.2Z"
                                />
                                <path className="pausemark" d="M5 4h5v16H5zm9 0h5v16h-5z" />
                            </svg>
                        </span>
                        <span className="action">{t("site.cinema.play")}</span>
                    </button>
                    <input
                        className="seek"
                        type="range"
                        min="0"
                        max="7"
                        step="0.01"
                        defaultValue="0"
                        aria-label={t("site.cinema.position")}
                    />
                    <span className="duration" aria-hidden="true">
                        <span className="elapsed">0:00</span> / 0:07
                    </span>
                    {scene === "spotlight" && (
                        <span className="mac">{t("site.hero.press.mac")}</span>
                    )}
                    <button className="again" type="button" aria-label={t("site.cinema.start")}>
                        <Icon name="replay" />
                    </button>
                </div>
            )}
        </figure>
    );
}

function Sound({ large = false }: { large?: boolean }) {
    const bars = large
        ? [8, 17, 11, 18, 32, 44, 20, 34, 21, 14, 37, 57, 27, 18, 26, 13, 8]
        : [5, 11, 17, 7, 12, 4];
    return (
        <span className="sound" aria-hidden="true">
            {bars.map((height, i) => (
                <i key={i} style={{ height }} />
            ))}
        </span>
    );
}

function Answer({ thread = false }: { thread?: boolean }) {
    return (
        <div className="answer">
            <div className="signature">
                <span className="perch">
                    <Kite />
                </span>
                <span className="wordmark">{t("site.brand.name")}</span>
                {!thread && <span className="timestamp">12:36</span>}
            </div>
            <div
                className="reply"
                dangerouslySetInnerHTML={{
                    __html: renderMarkdown(t(thread ? "site.cinema.response" : "site.hero.answer")),
                }}
            />
        </div>
    );
}

export function Spotlight() {
    return (
        <Player scene="spotlight" label={t("site.hero.stage.label")}>
            <div className="callbar">
                <Icon name="camera" />
                {t("site.call.title")}
                <div className="people" aria-hidden="true">
                    {[marcus, people[2], people[3]].map((name) => (
                        <span key={name}>{name?.charAt(0)}</span>
                    ))}
                    <span>+{people.length - 2}</span>
                </div>
            </div>
            <div className="presentation" aria-hidden="true">
                <div className="deck">
                    <div className="deckcopy">
                        <div className="decklabel">
                            <i />
                            {t("site.call.slide.review")}
                        </div>
                        <div className="decktitle">
                            {t("site.call.slide.mobile")} <em>{t("site.call.slide.checkout")}</em>
                        </div>
                        <div className="decknote">
                            {t("site.call.slide.guest")} <span /> {t("site.call.slide.address")}
                        </div>
                    </div>
                    <img className="metal" src="/checkout.svg" width="420" height="336" alt="" />
                </div>
                <div className="shade" />
            </div>
            <div className="exchange">
                <div className="caption">
                    <span className="avatar" aria-hidden="true">
                        {marcus[0]}
                    </span>
                    <span className="who">{marcus}</span>
                    <span className="question">{question}</span>
                </div>
                <Answer />
            </div>
            <div className="calltools" aria-hidden="true">
                <span>
                    <Icon name="mic" />
                </span>
                <span>
                    <Icon name="camera" />
                </span>
                <span>
                    <Icon name="screen" />
                </span>
                <span>
                    <Icon name="leave" />
                </span>
            </div>
            <div className="listening">
                <Sound />
                {t("site.cinema.listening")}
            </div>
        </Player>
    );
}

export function GoldThread() {
    return (
        <Player scene="thread" label={t("site.cinema.thread")}>
            <div className="source">
                <span className="avatar" aria-hidden="true">
                    {marcus[0]}
                </span>
                <b>{marcus}</b>
                <i />
                {t("site.call.title")}
            </div>
            <p className="quote">
                {t("site.cinema.question")}
                <br />
                <em>{t("site.cinema.emphasis")}</em>
            </p>
            <SoundWave across />
        </Player>
    );
}

export function Briefing() {
    const followUps = [
        { name: people[3], task: "site.cinema.terms", tone: "elena" },
        {
            name: people[4],
            task: "site.cinema.drafts",
            tone: "daniel",
            due: t("site.cinema.friday"),
        },
    ];
    return (
        <div className="wrap recap">
            <Player scene="briefing" label={t("site.cinema.recap")}>
                <div className="splitcall">
                    <div className="callname">
                        <Icon name="camera" />
                        {t("site.call.title")}
                    </div>
                    <div className="speaker">
                        <div className="portrait" aria-hidden="true">
                            {marcus[0]}
                        </div>
                        <div className="speakername">
                            <Sound />
                            {marcus}
                        </div>
                        <p className="asked">“{question}”</p>
                    </div>
                </div>
                <div className="folio" aria-hidden="true" />
                <div className="waiting" aria-hidden="true">
                    <div className="listenstate">
                        <Sound large />
                        {t("site.cinema.listening")}
                    </div>
                </div>
                <Answer />
                <div className="paper">
                    <div className="saved">
                        <Icon name="saved" />
                        {t("site.cinema.saved")}
                        <span>{stops.at(-1)?.time}</span>
                    </div>
                    <h2 className="briefhead">
                        <Kite />
                        <em>{t("site.cinema.briefing")}</em>
                    </h2>
                    {followUps.map(({ name, task, tone, due }) => (
                        <div key={task} className="task">
                            <div className="owner">
                                <span className={`avatar ${tone}`} aria-hidden="true">
                                    {name?.charAt(0)}
                                </span>
                                {name}
                                {due && <span className="due">{due}</span>}
                            </div>
                            <p>{t(task)}</p>
                        </div>
                    ))}
                </div>
            </Player>
        </div>
    );
}
