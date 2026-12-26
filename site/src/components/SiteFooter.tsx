import { t } from "@/lib/i18n";
import { accountFooterLinks, footerLinks, pageLinks } from "@/lib/links";
import { BrandMark } from "./BrandMark";

const NEEDS = [
    "site.footer.need.windows",
    "site.footer.need.mac",
    "site.footer.need.key",
    "site.footer.need.call",
];

function FooterLinks({ title, links }: { title: string; links: typeof footerLinks }) {
    // A link without a destination is not rendered (README.md › Links).
    const shown = links.filter(
        (link): link is { labelKey: string; href: string } => link.href !== null,
    );
    return (
        shown.length > 0 && (
            <nav aria-label={title} className="footer-col">
                <h2>{title}</h2>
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
        )
    );
}

export function SiteFooter() {
    return (
        <footer aria-label={t("site.footer.label")} className="wrap footer">
            <div className="footer-top">
                <div className="footer-brand">
                    <BrandMark />
                    <p>{t("site.footer.line")}</p>
                </div>
                <div className="footer-cols">
                    <FooterLinks title={t("site.footer.page")} links={pageLinks} />
                    <FooterLinks title={t("site.footer.get")} links={footerLinks} />
                    <FooterLinks title={t("site.account.title")} links={accountFooterLinks} />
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
