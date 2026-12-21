import { checkoutTicket } from "@/content/workspaces";
import { t } from "@/lib/i18n";
import { GoldEngraving } from "./GoldEngraving";
import { Icon } from "./Icon";
import { ProductChoice, ProductStill, type Crop } from "./ProductStill";

const steps = [
    { shot: "transcript", icon: "waveform" },
    { shot: "briefing", icon: "document" },
    { shot: "followup", icon: "email" },
] as const;

// Coordinates in the three native Checkout review captures, in pixels.
const decisions = [
    {
        topic: "rollout",
        transcript: [267, 211, 716, 65],
        briefing: [267, 297, 731, 65],
        followup: [570, 226, 426, 149],
    },
    {
        topic: "rollback",
        transcript: [270, 275, 726, 75],
        briefing: [267, 362, 731, 41],
        followup: [570, 226, 426, 149],
    },
    {
        topic: "alerts",
        transcript: [272, 410, 706, 70],
        briefing: [268, 486, 728, 40],
        followup: [570, 316, 426, 153],
    },
] as const satisfies readonly ({ topic: string } & Record<(typeof steps)[number]["shot"], Crop>)[];

export function DecisionTrail() {
    return (
        <section className="wrap" aria-labelledby="trail-title">
            <div className="product-plate decision-trail" id="outcomes">
                <GoldEngraving scene="paper" />
                <h2 id="trail-title" className="product-title">
                    {t("site.trail.lead")} <em>{t("site.trail.accent")}</em>
                </h2>
                {decisions.map((decision) => (
                    <ProductChoice
                        key={decision.topic}
                        group="decision"
                        value={decision.topic}
                        label={t(`site.trail.${decision.topic}`)}
                        initial={decision.topic === "alerts"}
                    >
                        <ol>
                            {steps.map(({ shot, icon }) => {
                                const key = `site.trail.${decision.topic}.${shot}`;
                                const source =
                                    shot === "followup"
                                        ? t("site.trail.email")
                                        : t(`${key}.source`);
                                const text = t(key);
                                return (
                                    <li key={shot}>
                                        <h3>
                                            <span>
                                                <Icon name={icon} />
                                            </span>
                                            {t(`site.product.${shot}`)}
                                        </h3>
                                        <div className="trail-excerpt">
                                            <ProductStill
                                                shot={shot}
                                                crop={decision[shot]}
                                                alt={`${source}. ${text}`}
                                            />
                                            {/* Reflow the same excerpt when a native row gets too small to read. */}
                                            <p>
                                                <strong>{source}</strong>
                                                {text}
                                            </p>
                                        </div>
                                    </li>
                                );
                            })}
                        </ol>
                        {decision.topic === "alerts" && (
                            <a className="trail-ticket" href="#workspaces" data-follow-ticket>
                                <Icon name="ticket" />
                                {t("site.trail.ticket", { number: checkoutTicket.number })}
                                <Icon name="out" />
                            </a>
                        )}
                    </ProductChoice>
                ))}
            </div>
        </section>
    );
}
