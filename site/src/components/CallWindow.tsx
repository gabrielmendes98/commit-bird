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

interface CallWindowProps {
    /** In the meeting sequence: which spoken line each tile lights up for. */
    talks?: Record<number, number>;
}

export function CallWindow({ talks }: CallWindowProps) {
    const tiles = [...people, t("site.call.you")];
    return (
        <div className="call" aria-hidden="true">
            <div className="call-bar">
                <span className="call-title">
                    <Icon name="camera" />
                    {t("site.call.title")}
                </span>
                <span className="call-meta">
                    {t("site.call.people")}
                    <span className="call-win">
                        <Icon name="win-min" />
                        <Icon name="win-max" />
                        <Icon name="win-close" />
                    </span>
                </span>
            </div>
            <div className="call-body">
                <div className="call-tiles">
                    {tiles.map((name, index) => (
                        <div key={name} className="call-tile" data-talk={talks?.[index]}>
                            <span className="call-avatar" data-tone={index}>
                                {name.charAt(0)}
                            </span>
                            <span className="call-name">
                                <Icon name={MUTED.has(index) ? "mic-off" : "mic"} />
                                {name}
                            </span>
                        </div>
                    ))}
                </div>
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
