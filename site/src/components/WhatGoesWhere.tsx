import { t } from "@/lib/i18n";
import { Icon } from "./Icon";
import { SectionHeading } from "./SectionHeading";

const STAYS = [
    "site.where.stays.history",
    "site.where.stays.documents",
    "site.where.stays.settings",
    "site.where.stays.key",
];

/** Who the app can be set to use, and for what. */
const PROVIDERS = ["openai", "groq", "codex", "cursor", "commitbird"];

/** Each thing that leaves this PC, and what comes back for it. */
const GOES = ["audio", "question", "screenshot", "notes"];

/*
 * The plain account of where a meeting's data goes, drawn as what it is: one box
 * for your computer, which holds what stays and, under that, what leaves; a box for the
 * provider, which says who it is and, under a rule, what it sends back; and two
 * lines across the gap for each thing, out and back. It names what leaves as clearly as what stays (README.md › Copy).
 */
export function WhatGoesWhere() {
    return (
        <section id="where" aria-labelledby="where-title" className="section border-t border-rule">
            <div className="wrap">
                <div className="where-head">
                    <SectionHeading id="where-title" text={t("site.where.title")} />
                    <p className="flow-note">{t("site.where.body")}</p>
                </div>
                <div className="flow">
                    <div className="flow-stays">
                        <h3 className="flow-title">
                            <Icon name="pc" />
                            {t("site.where.stays.title")}
                        </h3>
                        <ul>
                            {STAYS.map((key) => (
                                <li key={key}>{t(key)}</li>
                            ))}
                        </ul>
                    </div>
                    <div className="flow-goes">
                        <h3 className="flow-title">
                            <Icon name="out" />
                            {t("site.where.goes.title")}
                        </h3>
                        <p className="flow-title flow-back-title" aria-hidden="true">
                            <Icon name="back" />
                            {t("site.where.back.title")}
                        </p>
                        <ul>
                            {GOES.map((id) => (
                                <li key={id}>
                                    <span className="flow-what">{t(`site.where.goes.${id}`)}</span>
                                    <span className="flow-back">
                                        <span className="sr-only">{t("site.where.back.to")} </span>
                                        {t(`site.where.back.${id}`)}
                                    </span>
                                </li>
                            ))}
                        </ul>
                    </div>
                    <div className="flow-provider">
                        <h3 className="flow-title">
                            <Icon name="cloud" />
                            {t("site.where.provider.title")}
                        </h3>
                        <dl>
                            {PROVIDERS.map((id) => (
                                <div key={id}>
                                    <dt>{t(`site.where.provider.${id}`)}</dt>
                                    <dd>{t(`site.where.provider.${id}.does`)}</dd>
                                </div>
                            ))}
                        </dl>
                    </div>
                </div>
                <div id="permissions" className="privacy-questions">
                    {["audio", "accounts", "beta", "answers", "github"].map((topic) => (
                        <details key={topic}>
                            <summary>
                                {t(`site.where.${topic}.title`)}
                                <Icon name="plus" />
                            </summary>
                            <p>{t(`site.where.${topic}.body`)}</p>
                        </details>
                    ))}
                </div>
            </div>
        </section>
    );
}
