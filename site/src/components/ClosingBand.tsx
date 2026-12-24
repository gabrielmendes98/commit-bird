import { t } from "@/lib/i18n";
import { shortcutLabel } from "@/lib/keys";
import { primaryLink } from "@/lib/links";
import { ButtonLink } from "./ButtonLink";
import { CommitBird } from "./CommitBird";
import { SoundWave } from "./SoundWave";

export function ClosingBand() {
    return (
        <section aria-labelledby="closing-title" className="band">
            <div className="wrap band-inner">
                <div>
                    <h2 id="closing-title" className="heading band-title">
                        {t("site.closing.title")}
                    </h2>
                    <ButtonLink href={primaryLink.href} className="band-go">
                        {t(primaryLink.labelKey)}
                    </ButtonLink>
                    <p className="band-note">
                        <kbd>{shortcutLabel("HOTKEY")}</kbd> {t("site.closing.keys")}
                        <small>{t("site.closing.mac")}</small>
                    </p>
                </div>
                <div className="band-art">
                    <SoundWave repeat />
                    <CommitBird />
                </div>
            </div>
        </section>
    );
}
