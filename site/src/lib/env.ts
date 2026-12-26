/*
 * Read while the page is rendered, at build time. Everything has a default, so
 * a clean checkout builds with no env file (.env.example).
 */
import release from "../content/windows-release.json";
import mac from "../content/mac-release.json";

export const companyWebsite = "https://commitbird.com/";
export const repository = "https://github.com/gabrielmendes98/commit-bird";
const configuredDownloadUrl = import.meta.env.VITE_DOWNLOAD_URL?.trim();
if (configuredDownloadUrl && !/^(https:\/\/|\/(?![\/\\]))/i.test(configuredDownloadUrl)) {
    throw new Error("VITE_DOWNLOAD_URL must be an HTTPS URL or a root-relative file path.");
}

// The public address of the account service (../service). The page only links to
// it. Without one, the page has no sign-in or plan links.
function accountOrigin(value?: string) {
    if (!value) return null;
    const url = URL.parse(value);
    if (url?.protocol !== "https:" || ![url.origin, url.origin + "/"].includes(value)) {
        throw new Error("VITE_ACCOUNT_URL must be an HTTPS address without a path.");
    }
    return url.origin;
}
export const accountUrl = accountOrigin(import.meta.env.VITE_ACCOUNT_URL?.trim());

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
const preview = import.meta.env.VITE_DOWNLOAD_PREVIEW === "true";
const official = !preview && !configuredDownloadUrl && version !== null;
const bytes = official ? Number(size) : Number(import.meta.env.VITE_DOWNLOAD_BYTES);
export const env = {
    version: official ? version : import.meta.env.VITE_DOWNLOAD_VERSION?.trim() || null,
    megabytes: Number.isSafeInteger(bytes) && bytes > 0 ? (bytes / 1_000_000).toFixed(1) : null,
    preview,
    downloadUrl: official
        ? `${repository}/releases/download/v${version}/CommitBird-${version}-Setup.exe`
        : configuredDownloadUrl || null,
    releasesUrl: official ? `${repository}/releases/tag/v${version}` : `${repository}/releases`,
    official,
    sha256: official ? sha256 : null,
} as const;

type MacAsset = { target: string; bytes: number; sha256: string };
function macDownloads(pin: { version: string | null; assets: MacAsset[] }) {
    const { version, assets } = pin;
    if (version === null && Array.isArray(assets) && assets.length === 0) return [];
    const invalid = "Invalid macOS release metadata.";
    if (
        typeof version !== "string" ||
        !/^\d+\.\d+\.\d+$/.test(version) ||
        !Array.isArray(assets) ||
        !assets.length ||
        assets.length > 2
    )
        throw new Error(invalid);
    const seen = new Set<string>();
    return assets.map((asset) => {
        if (
            !asset ||
            !["macos-aarch64", "macos-x86_64"].includes(asset.target) ||
            seen.has(asset.target) ||
            !Number.isSafeInteger(asset.bytes) ||
            asset.bytes <= 0 ||
            typeof asset.sha256 !== "string" ||
            !/^[a-f0-9]{64}$/.test(asset.sha256)
        )
            throw new Error(invalid);
        seen.add(asset.target);
        return {
            ...asset,
            version,
            href: `${repository}/releases/download/v${version}/CommitBird-${version}-${asset.target}.zip`,
            notes: `${repository}/releases/tag/v${version}`,
            size: (asset.bytes / 1_000_000).toFixed(1),
        };
    });
}

// A local preview must never inherit production links or release claims.
export const macPackages = configuredDownloadUrl || env.preview ? [] : macDownloads(mac);
