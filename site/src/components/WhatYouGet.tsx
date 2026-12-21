import modes from "@/content/modes.json";
import { t } from "@/lib/i18n";
import { shortcutKeys, type ShortcutName } from "@/lib/keys";
import { KeyCap } from "./KeyCap";
import { OverlayDemo } from "./OverlayDemo";
import { SectionHeading } from "./SectionHeading";

/*
 * The three things the overlay's keys do, and a way to try each on this page.
 * The choices are radio buttons, and index.css moves, dims or hides the overlay
 * from which one is checked: no script. `id` is what the stylesheet looks for.
 */
interface Choice {
    id: string;
    labelKey: string;
}

// The app's opacity runs from 100% down to 30%.
const TRIES: readonly { name: string; labelKey: string; choices: readonly Choice[] }[] = [
    {
        name: "move",
        labelKey: "site.what.overlay.move",
        choices: [
            { id: "demo-left", labelKey: "site.what.demo.left" },
            { id: "demo-middle", labelKey: "site.what.demo.middle" },
            { id: "demo-right", labelKey: "site.what.demo.right" },
        ],
    },
    {
        name: "dim",
        labelKey: "site.what.overlay.dim",
        choices: [
            { id: "demo-100", labelKey: "site.what.demo.100" },
            { id: "demo-60", labelKey: "site.what.demo.60" },
            { id: "demo-30", labelKey: "site.what.demo.30" },
        ],
    },
    {
        name: "hide",
        labelKey: "site.what.overlay.hide",
        choices: [
            { id: "demo-shown", labelKey: "site.what.demo.shown" },
            { id: "demo-hidden", labelKey: "site.what.demo.hidden" },
        ],
    },
];

/** The lines of the page of notes under the overlay. Its answer agrees with them. */
const DOC_ROWS = ["launch", "ios", "next"];
const DOC_PLAN = [
    { id: "android", tone: "ready" },
    { id: "ios", tone: "blocked" },
];

/** What is chosen when the page loads. */
const START = new Set(["demo-right", "demo-100", "demo-shown"]);

const KEYS: Record<string, readonly ShortcutName[]> = {
    move: [
        "OVERLAY_LEFT_HOTKEY",
        "OVERLAY_UP_HOTKEY",
        "OVERLAY_DOWN_HOTKEY",
        "OVERLAY_RIGHT_HOTKEY",
    ],
    dim: ["OVERLAY_OPACITY_DOWN_HOTKEY", "OVERLAY_OPACITY_UP_HOTKEY"],
    hide: ["OVERLAY_TOGGLE_HOTKEY"],
};

/** Shortcuts that share their modifiers, drawn once: Ctrl + ← ↑ ↓ →. */
function KeyChoice({ shortcuts }: { shortcuts: readonly ShortcutName[] }) {
    const all = shortcuts.map((name) => shortcutKeys(name));
    const modifiers = (all[0] ?? []).slice(0, -1);
    return (
        <span className="combo">
            {modifiers.map((name) => (
                <span key={name} className="combo">
                    <KeyCap name={name} size="sm" />
                    <span className="combo-plus" aria-hidden="true">
                        +
                    </span>
                </span>
            ))}
            {all.map((keys) => {
                const last = keys[keys.length - 1] ?? "";
                return <KeyCap key={last} name={last} size="sm" />;
            })}
        </span>
    );
}

/*
 * Three more things the app gives you, each with a still of it.
 */
const TOUR: readonly {
    id: string;
    titleKey: string;
    bodyKey: string;
    altKey: string;
}[] = [
    {
        id: "history",
        titleKey: "site.what.history.title",
        bodyKey: "site.what.history.body",
        altKey: "site.what.history.alt",
    },
    {
        id: "transcript",
        titleKey: "site.what.transcript.title",
        bodyKey: "site.what.transcript.body",
        altKey: "site.what.transcript.alt",
    },
    {
        id: "modes",
        titleKey: "site.what.modes.title",
        bodyKey: "site.what.modes.body",
        altKey: "site.what.modes.alt",
    },
];

/** Narrow screens show the relevant pane of the same native window. */
function Shot({ name, alt }: { name: string; alt: string }) {
    return (
        <div className="show-frame">
            <img
                className="show-shot"
                src={`/shots/window-${name}.png`}
                alt={alt}
                width={1280}
                height={800}
                loading="lazy"
                decoding="async"
            />
        </div>
    );
}

/*
 * What the app gives you, each shown by the thing itself (docs/landing.md › What
 * you get): an overlay the reader can move, dim and hide, and three pages of
 * the app at their real size.
 */
export function WhatYouGet() {
    return (
        <section id="what" aria-labelledby="what-title" className="section">
            <div className="wrap">
                <SectionHeading id="what-title" text={t("site.what.title")} />

                <article className="feature">
                    <div className="feature-text">
                        <h3 className="tile-title">{t("site.what.overlay.title")}</h3>
                        <p className="tile-body">{t("site.what.overlay.body")}</p>
                        <p className="try-hint">{t("site.what.demo.hint")}</p>
                        {TRIES.map((group) => (
                            <fieldset key={group.name} className="try">
                                <legend>{t(group.labelKey)}</legend>
                                <KeyChoice shortcuts={KEYS[group.name] ?? []} />
                                <div className="seg">
                                    {group.choices.map((choice) => (
                                        <label key={choice.id}>
                                            <input
                                                type="radio"
                                                name={`demo-${group.name}`}
                                                id={choice.id}
                                                defaultChecked={START.has(choice.id)}
                                            />
                                            <span>{t(choice.labelKey)}</span>
                                        </label>
                                    ))}
                                </div>
                            </fieldset>
                        ))}
                    </div>
                    <div className="sheet">
                        {/* Something to see through to: the notes the answer is drawn from. */}
                        <div className="sheet-doc" aria-hidden="true">
                            <p className="doc-title">{t("site.what.doc.title")}</p>
                            <p className="doc-sub">{t("site.what.doc.sub")}</p>
                            <dl>
                                {DOC_ROWS.map((row) => (
                                    <div key={row}>
                                        <dt>{t(`site.what.doc.${row}`)}</dt>
                                        <dd>{t(`site.what.doc.${row}.value`)}</dd>
                                    </div>
                                ))}
                                <div className="doc-plan">
                                    <dt>{t("site.what.doc.plan")}</dt>
                                    <dd>
                                        {DOC_PLAN.map((row) => (
                                            <span key={row.id} data-tone={row.tone}>
                                                {t(`site.what.doc.plan.${row.id}`)}
                                                <i />
                                                {t(`site.what.doc.plan.${row.tone}`)}
                                            </span>
                                        ))}
                                    </dd>
                                </div>
                                <div>
                                    <dt>{t("site.what.doc.owner")}</dt>
                                    <dd>{t("site.what.doc.owner.value")}</dd>
                                </div>
                            </dl>
                        </div>
                        <OverlayDemo
                            className="demo-overlay"
                            variant="compact"
                            status="answer"
                            label={t("site.overlay.label.ask")}
                            markdown={t("site.what.overlay.sample")}
                            caption={t("site.what.overlay.caption")}
                        />
                    </div>
                </article>

                {/*
                 * Three more things. On a wide screen they are tabs over the window
                 * of the app: choosing one (a radio button, no script) turns the window
                 * to that page. On a narrower screen each has its still under it.
                 */}
                <div className="tour" role="group" aria-label={t("site.what.tour")}>
                    {TOUR.map((item, index) => (
                        <input
                            key={item.id}
                            className="tour-pick"
                            type="radio"
                            name="tour"
                            id={`tour-${item.id}`}
                            defaultChecked={index === 0}
                            aria-label={t(item.titleKey)}
                        />
                    ))}
                    {TOUR.map((item) => (
                        <div key={item.id} className="show" data-item={item.id}>
                            <div className="show-text">
                                <h3 className="tile-title">
                                    <label htmlFor={`tour-${item.id}`}>{t(item.titleKey)}</label>
                                </h3>
                                <p className="tile-body">
                                    {t(item.bodyKey, { count: modes.length })}
                                </p>
                            </div>
                            <Shot name={item.id} alt={t(item.altKey)} />
                        </div>
                    ))}
                </div>
            </div>
        </section>
    );
}
