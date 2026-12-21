import { env } from "./env";

const REPOSITORY = "https://github.com/gabrielmendes98/meeting-copilot";

/*
 * The page's one job. There is no release yet, so today the button leads to the
 * first set-up step, which has the build steps of each system. With
 * VITE_DOWNLOAD_URL set it becomes the download.
 * The label always says what the click does (README.md › Links).
 */
interface PrimaryLink {
    kind: "source" | "download";
    href: string;
    labelKey: string;
}

export const primaryLink: PrimaryLink = env.downloadUrl
    ? { kind: "download", href: env.downloadUrl, labelKey: "site.action.download" }
    : {
          kind: "source",
          href: "#setup",
          labelKey: "site.action.source",
      };

/** Where the build steps of each system are. The two apps live on two branches. */
export const buildLinks = {
    windows: `${REPOSITORY}/tree/rust-app/rust#build-and-run`,
    mac: `${REPOSITORY}/tree/main#setup`,
} as const;

export const links = {
    repository: REPOSITORY,
} as const;

interface FooterLink {
    labelKey: string;
    /** `null` until the destination exists; a link without one is not rendered. */
    href: string | null;
}

export const footerLinks: readonly FooterLink[] = [
    ...(primaryLink.kind === "download"
        ? [{ labelKey: primaryLink.labelKey, href: primaryLink.href }]
        : []),
    { labelKey: "site.action.build.windows", href: buildLinks.windows },
    { labelKey: "site.action.build.mac", href: buildLinks.mac },
    { labelKey: "site.action.github", href: links.repository },
    { labelKey: "site.footer.privacy", href: null },
    { labelKey: "site.footer.terms", href: null },
];

/** The sections of the page, for the footer. */
export const pageLinks: readonly { labelKey: string; href: string }[] = [
    { labelKey: "site.what.title", href: "#what" },
    { labelKey: "site.meeting.title", href: "#meeting" },
    { labelKey: "site.nav.outcomes", href: "#outcomes" },
    { labelKey: "site.nav.workspaces", href: "#workspaces" },
    { labelKey: "site.nav.code", href: "#code" },
    { labelKey: "site.setup.title", href: "#setup" },
    { labelKey: "site.where.title", href: "#where" },
];
