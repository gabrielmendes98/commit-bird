/*
 * Read while the page is rendered, at build time. Everything has a default, so
 * a clean checkout builds with no env file (.env.example).
 */
const configuredDownloadUrl = import.meta.env.VITE_DOWNLOAD_URL?.trim();
if (configuredDownloadUrl && !/^(https:\/\/|\/(?![\/\\]))/i.test(configuredDownloadUrl)) {
    throw new Error("VITE_DOWNLOAD_URL must be an HTTPS URL or a root-relative file path.");
}

const bytes = Number(import.meta.env.VITE_DOWNLOAD_BYTES);
export const env = {
    version: import.meta.env.VITE_DOWNLOAD_VERSION?.trim() || null,
    megabytes: Number.isSafeInteger(bytes) && bytes > 0 ? (bytes / 1_000_000).toFixed(1) : null,
    preview: import.meta.env.VITE_DOWNLOAD_PREVIEW === "true",
    downloadUrl: configuredDownloadUrl || null,
} as const;
