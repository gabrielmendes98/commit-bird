import { people } from "@/content/meeting";
import { t } from "@/lib/i18n";
import { Icon } from "./Icon";

/*
 * The call the overlay floats over: a window with tiles, drawn in CSS. It is
 * scenery, so it is hidden from screen readers, and it is no real product's
 * interface (README.md › Identity).
 */

// Who has their microphone off: a call where everyone is live looks staged.
const MUTED = new Set([0, 2, 5]);

// What the shared slide in the hero says. The overlay's answer there agrees with it.
const SLIDE_ROWS = [
    {
        labelKey: "site.call.slide.checkout",
        valueKey: "site.call.slide.checkout.state",
        tone: "in",
    },
    {
        labelKey: "site.call.slide.address",
        valueKey: "site.call.slide.address.state",
        tone: "doing",
    },
    { labelKey: "site.call.slide.fraud", valueKey: "site.call.slide.fraud.state", tone: "same" },
];

interface CallWindowProps {
    /** Which tile is talking. */
    speaking?: number;
    /** How long the call has run, as a call app shows it. */
    time?: string;
    /** The line the call's captions show: who said it, and what. */
    caption?: { name: string; text: string };
    /** Someone is sharing a slide: on a wide screen it takes the room and the tiles line up beside it. */
    presenting?: boolean;
    /** In the meeting sequence: which spoken line each tile lights up for. */
    talks?: Record<number, number>;
}

export function CallWindow({
    speaking = 4,
    time,
    caption,
    presenting = false,
    talks,
}: CallWindowProps) {
    const tiles = [...people, t("site.call.you")];
    return (
        <div className="call" data-layout={presenting ? "presenting" : "grid"} aria-hidden="true">
            <div className="call-bar">
                <span className="call-title">
                    <Icon name="camera" />
                    {t("site.call.title")}
                </span>
                <span className="call-meta">
                    {time && <span className="call-time">{time}</span>}
                    {t("site.call.people")}
                    <span className="call-win">
                        <Icon name="win-min" />
                        <Icon name="win-max" />
                        <Icon name="win-close" />
                    </span>
                </span>
            </div>
            <div className="call-body">
                {presenting && (
                    <div className="call-slide">
                        <div className="slide-text">
                            <p className="slide-head">
                                <span className="slide-title">{t("site.call.slide.title")}</span>
                                <span>{t("site.call.slide.by")}</span>
                            </p>
                            <ul>
                                {SLIDE_ROWS.map((row) => (
                                    <li key={row.labelKey} data-tone={row.tone}>
                                        <span>{t(row.labelKey)}</span>
                                        <span>{t(row.valueKey)}</span>
                                    </li>
                                ))}
                            </ul>
                        </div>
                        {/* What the slide is about: the form that ships. */}
                        <div className="slide-mock">
                            <p>{t("site.call.mock.title")}</p>
                            <span className="mock-field">{t("site.call.mock.email")}</span>
                            <span className="mock-field">
                                {t("site.call.mock.address")}
                                <em>{t("site.call.mock.todo")}</em>
                            </span>
                            <span className="mock-button">{t("site.call.mock.button")}</span>
                        </div>
                    </div>
                )}
                <div className="call-tiles">
                    {tiles.map((name, index) => (
                        <div
                            key={name}
                            className="call-tile"
                            data-speaking={index === speaking || undefined}
                            data-talk={talks?.[index]}
                        >
                            <span className="call-avatar" data-tone={index}>
                                {name.charAt(0)}
                            </span>
                            <span className="call-name">
                                <Icon name={MUTED.has(index) ? "mic-off" : "mic"} />
                                {name}
                            </span>
                        </div>
                    ))}
                    {presenting && <span className="call-more">{t("site.call.more")}</span>}
                </div>
                {caption && (
                    <p className="call-caption">
                        <b>{caption.name}</b>
                        {caption.text}
                    </p>
                )}
            </div>
            <div className="call-controls">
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
                    <Icon name="captions" />
                </span>
                <span className="call-leave">
                    <Icon name="leave" />
                </span>
            </div>
        </div>
    );
}
