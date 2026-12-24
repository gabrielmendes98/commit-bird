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
        transcript: [385, 224, 507, 29],
        briefing: [331, 321, 839, 75],
        followup: [642, 433, 389, 77],
    },
    {
        topic: "rollback",
        transcript: [385, 253, 660, 30],
        briefing: [331, 396, 839, 46],
        followup: [642, 433, 389, 77],
    },
    {
        topic: "alerts",
        transcript: [385, 253, 660, 30],
        briefing: [331, 532, 839, 48],
        followup: [642, 511, 389, 86],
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
