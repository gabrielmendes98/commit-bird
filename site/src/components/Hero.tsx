import { Fragment } from "react";
import { t } from "@/lib/i18n";
import { primaryLink } from "@/lib/links";
import { ButtonLink } from "./ButtonLink";
import { Spotlight } from "./Cinema";
import { Icon } from "./Icon";
import { SoundWave } from "./SoundWave";

const FACTS = ["site.hero.facts.systems", "site.hero.facts.key", "site.hero.facts.account"];
const LINES = ["site.hero.title.1", "site.hero.title.2"];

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
                                <a href="#outcomes" className="text-link link-icon text-[16px]">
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

                <Spotlight />
            </div>
        </section>
    );
}
