/*
 * Read while the page is rendered, at build time. Everything has a default, so
 * a clean checkout builds with no env file (.env.example).
 */
import release from "../content/windows-release.json";

export const companyWebsite = "https://commitbird.com/";
export const repository = "https://github.com/gabrielmendes98/meeting-copilot";
const configuredDownloadUrl = import.meta.env.VITE_DOWNLOAD_URL?.trim();
if (configuredDownloadUrl && !/^(https:\/\/|\/(?![\/\\]))/i.test(configuredDownloadUrl)) {
    throw new Error("VITE_DOWNLOAD_URL must be an HTTPS URL or a root-relative file path.");
}

// scripts/connect-windows-release.ps1 pins the exact installer tested on Windows.
// Local overrides must never inherit the official download's metadata.
const { version, bytes: size, sha256 } = release;
if (
    (version !== null || size !== null || sha256 !== null) &&
    (!/^\d+\.\d+\.\d+$/.test(version ?? "") ||
        !Number.isSafeInteger(size) ||
        Number(size) <= 0 ||
        !/^[a-f0-9]{64}$/.test(sha256 ?? ""))
) {
    throw new Error("Invalid Windows release metadata.");
}
const official = !configuredDownloadUrl && version !== null;
const bytes = official ? Number(size) : Number(import.meta.env.VITE_DOWNLOAD_BYTES);
export const env = {
    version: official ? version : import.meta.env.VITE_DOWNLOAD_VERSION?.trim() || null,
    megabytes: Number.isSafeInteger(bytes) && bytes > 0 ? (bytes / 1_000_000).toFixed(1) : null,
    preview: !official && import.meta.env.VITE_DOWNLOAD_PREVIEW === "true",
    downloadUrl: official
        ? `${repository}/releases/download/v${version}/Commitbird-${version}-Setup.exe`
        : configuredDownloadUrl || null,
    releasesUrl: official ? `${repository}/releases/tag/v${version}` : `${repository}/releases`,
    official,
} as const;
