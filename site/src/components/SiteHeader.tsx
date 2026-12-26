import { t } from "@/lib/i18n";
import { cn } from "@/lib/cn";
import { accountLinks, links } from "@/lib/links";
import { BrandMark } from "./BrandMark";

// The sections, by short names. On a narrow screen only one link is kept: Sign in
// when there is an account service, otherwise GitHub.
const SECTIONS = [
    { labelKey: "site.nav.what", href: "#what" },
    { labelKey: "site.nav.meeting", href: "#meeting" },
    { labelKey: "site.nav.outcomes", href: "#outcomes" },
    { labelKey: "site.nav.workspaces", href: "#workspaces" },
    { labelKey: "site.nav.code", href: "#code" },
    { labelKey: "site.nav.download", href: "#platforms" },
    { labelKey: "site.nav.where", href: "#where" },
];

export function SiteHeader() {
    return (
        <header className="wrap site-header">
            <a href="#top" aria-label={t("site.brand.home")} className="rounded-md">
                <BrandMark />
            </a>
            <nav aria-label={t("site.nav.label")} className="site-nav">
                {SECTIONS.map((section) => (
                    <a key={section.href} href={section.href} className="nav-link max-lg:hidden">
                        {t(section.labelKey)}
                    </a>
                ))}
                <a
                    href={links.repository}
                    className={cn("nav-link", accountLinks ? "max-lg:hidden" : "nav-out")}
                >
                    {t("site.action.github")}
                </a>
                {accountLinks && (
                    <a href={accountLinks.signIn} className="nav-link nav-out">
                        {t("site.account.signIn")}
                    </a>
                )}
            </nav>
        </header>
    );
}
