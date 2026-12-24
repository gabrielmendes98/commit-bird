import { t } from "@/lib/i18n";

/** Outlined lettering keeps the Commit Bird signature independent of font loading. */
export function BrandMark() {
    return (
        <img
            src="/lockup-light.svg"
            alt={t("site.brand.name")}
            width={154}
            height={29}
            className="block h-auto w-[154px] max-w-full"
        />
    );
}
