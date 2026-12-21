import { renderToStaticMarkup } from "react-dom/server";
import { t } from "@/lib/i18n";
import { LandingPage } from "./LandingPage";

export interface RenderedPage {
    /** Tags for `<head>`: the page's title and description. */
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
            </>,
        ),
        html: renderToStaticMarkup(<LandingPage />),
    };
}
