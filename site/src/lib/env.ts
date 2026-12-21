/*
 * Read while the page is rendered, at build time. Everything has a default, so
 * a clean checkout builds with no env file (.env.example).
 */
const configuredDownloadUrl: unknown = import.meta.env.VITE_DOWNLOAD_URL;

export const env = {
    /** The release file's address, once a release exists; otherwise `null`. */
    downloadUrl:
        typeof configuredDownloadUrl === "string" && configuredDownloadUrl.length > 0
            ? configuredDownloadUrl
            : null,
} as const;
