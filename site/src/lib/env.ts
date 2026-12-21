/*
 * Read while the page is rendered, at build time. Everything has a default, so
 * a clean checkout builds with no env file (.env.example).
 */
const configuredDownloadUrl = import.meta.env.VITE_DOWNLOAD_URL?.trim();
if (configuredDownloadUrl && !/^(https:\/\/|\/(?![\/\\]))/i.test(configuredDownloadUrl)) {
    throw new Error("VITE_DOWNLOAD_URL must be an HTTPS URL or a root-relative file path.");
}

export const env = {
    downloadUrl: configuredDownloadUrl || null,
} as const;
