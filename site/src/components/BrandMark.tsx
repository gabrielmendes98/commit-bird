import { t } from "@/lib/i18n";

/** Outlined lettering keeps the Kite signature independent of font loading. */
export function BrandMark() {
    return (
        <img
            src="/lockup-light.svg"
            alt={t("site.brand.name")}
            width={178}
            height={28}
            className="block h-auto w-[178px] max-w-full"
        />
    );
}
