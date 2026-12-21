import { Fragment, type CSSProperties } from "react";
import { t } from "@/lib/i18n";
import { shortcutLabel } from "@/lib/keys";
import { primaryLink } from "@/lib/links";
import { ButtonLink } from "./ButtonLink";
import { CallWindow } from "./CallWindow";
import { Icon } from "./Icon";
import { KeyCombo } from "./KeyCap";
import { Kite } from "./Kite";
import { OverlayDemo } from "./OverlayDemo";
import { SoundWave } from "./SoundWave";

const FACTS = ["site.hero.facts.systems", "site.hero.facts.key", "site.hero.facts.account"];
const LINES = ["site.hero.title.1", "site.hero.title.2"];

/** When a part of the first screen arrives, after the page loads (index.css, `.enter`). */
const delay = (ms: number) => ({ "--d": `${ms}ms` }) as CSSProperties;

/*
 * The first screen (docs/landing.md › Hero): the headline across the top, under
 * it what it is and what to do, and under them the product itself: a call with a slide someone
 * is sharing and a question someone just asked, and over its lower edge the
 * overlay of the app, answering.
 */
export function Hero() {
    return (
        <section aria-labelledby="hero-title" className="hero">
            <div className="wrap">
                <div className="hero-top">
                    <SoundWave />
                    {/* The words are there from the first frame; the picture builds under them. */}
                    <h1 id="hero-title" className="heading hero-title">
                        {LINES.map((key, index) => (
                            <Fragment key={key}>
                                {index > 0 && " "}
                                <span>{t(key)}</span>
                            </Fragment>
                        ))}
                    </h1>
                    <div className="hero-row">
                        <p className="hero-lede">{t("site.hero.body")}</p>
                        <div className="hero-foot">
                            <div className="hero-actions">
                                <ButtonLink href={primaryLink.href}>
                                    {t(primaryLink.labelKey)}
                                </ButtonLink>
                                <a href="#meeting" className="text-link link-icon text-[16px]">
                                    {t("site.hero.secondary")}
                                    <Icon name="down" />
                                </a>
                            </div>
                            <ul className="facts">
                                {FACTS.map((key) => (
                                    <li key={key}>{t(key)}</li>
                                ))}
                            </ul>
                        </div>
                    </div>
                </div>

                <div className="hero-stage">
                    <div className="stage enter" style={delay(80)}>
                        <CallWindow
                            presenting
                            speaking={1}
                            caption={{
                                name: t("site.call.caption.name"),
                                text: t("site.call.caption.text"),
                            }}
                        />
                    </div>
                    {/* How the question was put: the keys, which go down once as the page loads. */}
                    <p className="hero-keys" aria-hidden="true">
                        <span>
                            {t("site.hero.press")}
                            <small>{t("site.hero.press.mac")}</small>
                        </span>
                        <KeyCombo shortcut="SCREEN_ASSIST_HOTKEY" size="lg" />
                        <span className="hero-flight">
                            <Kite />
                        </span>
                    </p>
                    <OverlayDemo
                        className="hero-overlay"
                        status="answer"
                        label={t("site.overlay.label.ask")}
                        before={{
                            label: t("site.overlay.status.recording"),
                            text: t("site.overlay.listening", { keys: shortcutLabel("HOTKEY") }),
                        }}
                        markdown={t("site.hero.answer")}
                        caption={t("site.hero.stage.label")}
                        clock="12:36"
                        pressed="SCREEN_ASSIST_HOTKEY"
                        stream
                    />
                </div>
            </div>
        </section>
    );
}
