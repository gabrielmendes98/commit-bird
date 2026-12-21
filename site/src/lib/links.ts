import { env } from "./env";

const REPOSITORY = "https://github.com/gabrielmendes98/meeting-copilot";

export const primaryLink = { href: "#download", labelKey: "site.action.get" } as const;

// Keep the file, the button label and the second step of the guide in sync.
export const windowsDownload = {
    href: env.downloadUrl ?? `${REPOSITORY}/archive/refs/heads/rust-app.zip`,
    kind: !env.downloadUrl
        ? "source"
        : /\.zip$/i.test(new URL(env.downloadUrl, REPOSITORY).pathname)
          ? "portable"
          : "installer",
    labelKey: env.downloadUrl ? "site.action.download" : "site.download.source",
} as const;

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
    primaryLink,
    { labelKey: "site.action.build.windows", href: buildLinks.windows },
    { labelKey: "site.action.build.mac", href: buildLinks.mac },
    { labelKey: "site.action.github", href: links.repository },
    { labelKey: "site.footer.permissions", href: "#permissions" },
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
