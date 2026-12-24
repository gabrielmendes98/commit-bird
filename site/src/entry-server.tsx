import { renderToStaticMarkup } from "react-dom/server";
import { companyWebsite } from "@/lib/env";
import { t } from "@/lib/i18n";
import { LandingPage } from "./LandingPage";

export interface RenderedPage {
    /** Search and sharing metadata in the prerendered head. */
    head: string;
    /** The whole of `<body>`. */
    html: string;
}

export function render(): RenderedPage {
    return {
        head: renderToStaticMarkup(
            <>
                <title>{t("site.meta.title")}</title>
                <meta name="description" content={t("site.meta.description")} />
                <link rel="canonical" href={companyWebsite} />
                <meta property="og:type" content="website" />
                <meta property="og:site_name" content={t("site.brand.name")} />
                <meta property="og:url" content={companyWebsite} />
                <meta property="og:title" content={t("site.meta.title")} />
                <meta property="og:description" content={t("site.meta.description")} />
                <meta property="og:image" content={`${companyWebsite}commit-bird.png`} />
                <meta property="og:image:alt" content={t("site.brand.name")} />
                <meta name="twitter:card" content="summary_large_image" />
            </>,
        ),
        html: renderToStaticMarkup(<LandingPage />),
    };
}
