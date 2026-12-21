import { t } from "@/lib/i18n";
import { footerLinks, pageLinks } from "@/lib/links";
import { BrandMark } from "./BrandMark";

const NEEDS = [
    "site.footer.need.windows",
    "site.footer.need.mac",
    "site.footer.need.key",
    "site.footer.need.call",
];

export function SiteFooter() {
    // A link without a destination is not rendered (README.md › Links).
    const shown = footerLinks.filter(
        (link): link is { labelKey: string; href: string } => link.href !== null,
    );
    return (
        <footer aria-label={t("site.footer.label")} className="wrap footer">
            <div className="footer-top">
                <div className="footer-brand">
                    <BrandMark />
                    <p>{t("site.footer.line")}</p>
                </div>
                <div className="footer-cols">
                    <nav aria-label={t("site.footer.page")} className="footer-col">
                        <h2>{t("site.footer.page")}</h2>
                        <ul>
                            {pageLinks.map((link) => (
                                <li key={link.href}>
                                    <a href={link.href} className="foot-link">
                                        {t(link.labelKey)}
                                    </a>
                                </li>
                            ))}
                        </ul>
                    </nav>
                    <nav aria-label={t("site.footer.get")} className="footer-col">
                        <h2>{t("site.footer.get")}</h2>
                        <ul>
                            {shown.map((link) => (
                                <li key={link.labelKey}>
                                    <a href={link.href} className="foot-link">
                                        {t(link.labelKey)}
                                    </a>
                                </li>
                            ))}
                        </ul>
                    </nav>
                    <div className="footer-col">
                        <h2>{t("site.footer.need")}</h2>
                        <ul>
                            {NEEDS.map((key) => (
                                <li key={key}>{t(key)}</li>
                            ))}
                        </ul>
                    </div>
                </div>
            </div>
            <div className="footer-notes">
                <p>{t("site.footer.consent")}</p>
                <p>{t("site.footer.examples")}</p>
            </div>
        </footer>
    );
}
