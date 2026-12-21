import { people, spoken } from "@/content/meeting";
import { t } from "@/lib/i18n";
import { CallWindow } from "./CallWindow";

/*
 * What is on the screen during the example meeting, under the overlay: the window
 * of the call, what is said in it, a chart someone shares, and at the end the
 * History page of the app in place of the call. It is scenery
 * for the scroll-driven sequence (docs/landing.md › One meeting, start to finish),
 * so it is hidden from screen readers and from the static layout; everything the
 * section says is in the stops themselves.
 *
 * `data-at` is the stop a layer belongs to (MeetingClock gives each its stretch
 * of the scroll).
 */

// The slide someone shares at 19:05: the figures the overlay's answer reads off it.
const WEEKS = 6;
export const FUNNEL = [
    { labelKey: "site.scene.share.cart", value: 100 },
    { labelKey: "site.scene.share.details", value: 78 },
    { labelKey: "site.scene.share.payment", value: 61 },
    { labelKey: "site.scene.share.paid", value: 22 },
];

interface MeetingSceneProps {
    /** The stops a chart is shared at and the call ends at. */
    shared: number;
    ended: number;
}

// Which tile lights up for which spoken line.
// The last line is said over the shared slide, where no tile shows.
const talks = Object.fromEntries(spoken.slice(0, -1).map((line, index) => [line.who, index]));

export function MeetingScene({ shared, ended }: MeetingSceneProps) {
    return (
        <div className="screen scene" aria-hidden="true">
            {/* The window of the call. When the session ends (`data-dim`) it steps back. */}
            <div className="stage scene-window" data-dim={ended}>
                <CallWindow speaking={-1} talks={talks} />

                {/* The captions of the call, one line at a time (`data-line`). */}
                {spoken.map((line, index) => (
                    <p key={line.textKey} className="scene-line" data-line={index}>
                        <b>{people[line.who]}</b>
                        {t(line.textKey)}
                    </p>
                ))}

                <div className="scene-layer scene-share" data-at={shared}>
                    <p className="share-by">{t("site.scene.share.by")}</p>
                    <div className="share-slide">
                        <p className="share-title">{t("site.scene.share.title")}</p>
                        <div className="share-figure">
                            <span className="share-big">{t("site.scene.share.figure")}</span>
                            <span className="share-note">{t("site.scene.share.note")}</span>
                            <div className="share-weeks">
                                {Array.from({ length: WEEKS }, (_, week) => (
                                    <span key={week} />
                                ))}
                            </div>
                        </div>
                        <ol className="share-funnel">
                            {FUNNEL.map((step) => (
                                <li key={step.labelKey}>
                                    <span>{t(step.labelKey)}</span>
                                    <span className="share-bar">
                                        <span style={{ width: `${step.value}%` }} />
                                    </span>
                                    <span className="share-value">{step.value}%</span>
                                </li>
                            ))}
                        </ol>
                        <span className="scene-select" data-draw={shared} />
                    </div>
                </div>
            </div>

            {/* Saved meetings uses the same window as the product tour. */}
            <div className="scene-layer scene-history" data-at={ended}>
                <div className="history-window">
                    <img
                        src="/shots/window-history.png"
                        alt=""
                        width={1280}
                        height={800}
                        loading="lazy"
                        decoding="async"
                    />
                    {/* Mark the first card, Weekly product sync. */}
                    <span className="scene-saved" data-saved={ended} />
                </div>
            </div>
        </div>
    );
}
