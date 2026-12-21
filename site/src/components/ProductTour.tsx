import { t } from "@/lib/i18n";
import { Kite } from "./Kite";
import { GoldEngraving } from "./GoldEngraving";
import { Icon, type IconName } from "./Icon";
import { ProductChoice, ProductStill, type Capture, type Crop } from "./ProductStill";

const draft = [570, 182, 426, 463] as const;
const gallery: readonly { shot: Capture; icon: IconName; full?: Crop; detail: Crop }[] = [
    { shot: "glance", icon: "waveform", full: [14, 10, 518, 297], detail: [27, 74, 478, 130] },
    { shot: "live", icon: "workspace", detail: [334, 88, 595, 152] },
    { shot: "briefing", icon: "document", detail: [269, 292, 385, 111] },
    { shot: "followup", icon: "email", detail: draft },
];

export function ProductGallery() {
    return (
        <article
            className="product-plate product-gallery"
            id="gallery"
            aria-label={t("site.product.gallery")}
        >
            <div className="gallery-stage" aria-hidden="true">
                <GoldEngraving scene="gallery" />
                <div className="gallery-base" />
            </div>
            {gallery.map(({ shot, icon, full, detail }) => (
                <ProductChoice
                    key={shot}
                    group="gallery"
                    value={shot}
                    label={t(`site.product.${shot}`)}
                    icon={icon}
                    initial={shot === "glance"}
                >
                    <h3 className="product-title">
                        {t(`site.gallery.${shot}.lead`)} <em>{t(`site.gallery.${shot}.accent`)}</em>
                    </h3>
                    <div className="gallery-window">
                        <div className="gallery-full">
                            <ProductStill
                                shot={shot}
                                crop={full}
                                alt={t(`site.gallery.${shot}.alt`)}
                            />
                        </div>
                        <div className="gallery-focus">
                            <ProductStill
                                shot={shot}
                                crop={detail}
                                alt={`${t(`site.gallery.${shot}.context`)} ${t(`site.gallery.${shot}.detail`)}`}
                            />
                            <p>
                                <strong>{t(`site.gallery.${shot}.context`)}</strong>
                                {t(`site.gallery.${shot}.detail`)}
                            </p>
                        </div>
                    </div>
                </ProductChoice>
            ))}
            <label className="gallery-zoom">
                <input type="checkbox" aria-label={t("site.gallery.zoom")} />
                <span>
                    <Icon name="zoom" />
                </span>
            </label>
        </article>
    );
}

const features: readonly { shot: Capture; icon: IconName; crop: Crop }[] = [
    { shot: "briefing", icon: "document", crop: [264, 284, 394, 300] },
    { shot: "board", icon: "tasks", crop: [257, 235, 359, 222] },
    { shot: "followup", icon: "email", crop: draft },
];

export function FeatureCloseup() {
    return (
        <article
            className="product-plate product-features"
            id="features"
            aria-labelledby="feature-title"
        >
            <div className="feature-heading">
                <div className="feature-signature">
                    <Kite />
                    {t("site.brand.name")}
                </div>
                <h3 id="feature-title" className="product-title">
                    {t("site.features.lead")} <em>{t("site.features.accent")}</em>
                </h3>
            </div>
            <div className="feature-metal" aria-hidden="true">
                <GoldEngraving scene="folds" />
            </div>
            {features.map(({ shot, icon, crop }) => (
                <ProductChoice
                    key={shot}
                    group="feature"
                    value={shot}
                    label={t(`site.product.${shot}`)}
                    description={t(`site.features.${shot}.body`)}
                    icon={icon}
                    initial={shot === "followup"}
                >
                    <div className="feature-print">
                        <div className="feature-mount">
                            <ProductStill
                                shot={shot}
                                crop={crop}
                                alt={t(`site.features.${shot}.alt`)}
                            />
                        </div>
                        {shot === "board" && (
                            <div className="feature-owners">
                                <ProductStill
                                    shot="board"
                                    crop={[721, 281, 271, 172]}
                                    alt={t("site.features.owners")}
                                />
                            </div>
                        )}
                    </div>
                </ProductChoice>
            ))}
        </article>
    );
}
