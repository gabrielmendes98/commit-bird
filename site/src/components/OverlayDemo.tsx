import type { CSSProperties } from "react";
import type { OverlayStatus } from "@/content/meeting";
import { cn } from "@/lib/cn";
import { t } from "@/lib/i18n";
import { shortcutLabel, type ShortcutName } from "@/lib/keys";
import { renderMarkdown, streamWords } from "@/lib/markdown";

/*
 * The app's overlay, drawn by its own stylesheet (README.md › The overlay on the
 * page). The structure and class names follow ../../../src/overlay/index.html;
 * the labels are the ones the Windows app shows.
 *
 * It is a picture of the interface, so its controls are `inert`: not tab stops,
 * and not announced. The status and the answer are real text.
 */

// The keys in the overlay's header, in the app's order. Stealth is left out
// (README.md › Copy).
const CHIPS: readonly { labelKey: string; shortcut: ShortcutName }[] = [
    { labelKey: "site.overlay.chip.record", shortcut: "HOTKEY" },
    { labelKey: "site.overlay.chip.ask", shortcut: "SCREEN_ASSIST_HOTKEY" },
    { labelKey: "site.overlay.chip.improve", shortcut: "IMPROVE_SOLUTION_HOTKEY" },
    { labelKey: "site.overlay.chip.screenshot", shortcut: "SCREENSHOT_HOTKEY" },
    { labelKey: "site.overlay.chip.fullScreenshot", shortcut: "FULL_SCREENSHOT_HOTKEY" },
    { labelKey: "site.overlay.chip.toggle", shortcut: "OVERLAY_TOGGLE_HOTKEY" },
];

interface OverlayDemoProps {
    status: OverlayStatus;
    /** The status pill's text. */
    label: string;
    /** What the overlay says, as Markdown. */
    markdown: string;
    /** What a screen reader calls this picture. */
    caption: string;
    /** `full` is the whole overlay; `compact` keeps the status and the text. */
    variant?: "full" | "compact";
    /** Bring the words in one after another: once, or as the reader scrolls (index.css). */
    stream?: boolean | "scroll";
    /** The background opacity, 0.3 to 1, as the app's opacity keys set it. */
    opacity?: number;
    /** The session clock, while a session is running. */
    clock?: string;
    /** Its pill and text until the keys went down; only the opening sequence shows them. */
    before?: { label: string; text: string };
    /** The key the example shows being pressed, once (index.css, `key-press`). */
    pressed?: ShortcutName;
    className?: string;
}

export function OverlayDemo({
    status,
    label,
    markdown,
    caption,
    variant = "full",
    stream = false,
    opacity = 1,
    clock,
    before,
    pressed,
    className,
}: OverlayDemoProps) {
    const html = renderMarkdown(markdown);
    // As overlay.js sets them: text stays readable until the background is half gone.
    const cardStyle = {
        "--background-opacity": String(opacity),
        "--text-opacity": String(Math.min(1, opacity * 2)),
    } as CSSProperties;

    return (
        <figure className={cn("mc-overlay", className)} data-variant={variant} aria-label={caption}>
            <div className="card" data-status={status} style={cardStyle}>
                <header className="row">
                    <span className="drag-handle" aria-hidden="true">
                        ⠿
                    </span>
                    <span className="pill-slot">
                        <span className="pill">{label}</span>
                        {before && (
                            <span className="pill pill-before" aria-hidden="true">
                                {before.label}
                            </span>
                        )}
                    </span>
                    <div className="shortcuts" aria-hidden="true">
                        {CHIPS.map(({ labelKey, shortcut }) => (
                            <span
                                key={shortcut}
                                className="shortcut-item"
                                data-pressed={shortcut === pressed || undefined}
                            >
                                <span>{t(labelKey)}</span>
                                <kbd>{shortcutLabel(shortcut)}</kbd>
                            </span>
                        ))}
                    </div>
                </header>
                {before && (
                    <p className="before" aria-hidden="true">
                        {before.text}
                    </p>
                )}
                <div
                    className={cn(
                        "text markdown",
                        stream && (stream === "scroll" ? "scrub" : "stream"),
                    )}
                    dangerouslySetInnerHTML={{ __html: stream ? streamWords(html) : html }}
                />
                <div className="overlay-composer" inert aria-hidden="true">
                    <input placeholder={t("site.overlay.composer")} readOnly tabIndex={-1} />
                    <button type="button" tabIndex={-1}>
                        ↵
                    </button>
                </div>
                <div className="overlay-toolbar" inert aria-hidden="true">
                    <button className="widget-brand" type="button" tabIndex={-1}>
                        <img src="/kite.svg" alt="" width={28} height={28} />
                    </button>
                    <div className="widget-controls">
                        <label className="screen-switch">
                            <input type="checkbox" tabIndex={-1} />{" "}
                            <span>{t("site.overlay.screen")}</span>
                        </label>
                        <label className="widget-mode">
                            <select tabIndex={-1} defaultValue="general">
                                <option value="general">{t("site.overlay.mode")}</option>
                            </select>
                        </label>
                        <button type="button" tabIndex={-1}>
                            {t(clock ? "site.overlay.pause" : "site.overlay.listen")}
                        </button>
                    </div>
                    {clock && <output className="overlay-clock">{clock}</output>}
                    <button type="button" tabIndex={-1}>
                        {t("site.overlay.history")}
                    </button>
                    <span className="overlay-more">•••</span>
                </div>
            </div>
        </figure>
    );
}
