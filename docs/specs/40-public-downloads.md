# 40 · Production website and download integration

[Launch plan](README.md) · [website](09-website.md) · [brand](18-brand.md)

Serve the correct signed build and account links from commitbird.com.

## Acceptance

- [ ] **PUBLIC-01** Check apex and www routing, HTTPS, redirects, metadata, keyboard access and mobile layout. Serve only verified versions with hash, size and release notes. Show a clear unavailable state when an artifact is absent.
- [ ] **PUBLIC-02** Use a fresh browser for download, install, permissions, activation and first transcript. Verify user-selected architecture and alternative platforms. Keep sandbox endpoints and paid offers out of beta.

## Public journey

Use the files from [spec 38](38-trusted-installers.md) and the API origin from [spec 35](35-deployment.md). Exercise download first and sign-in first. Include an unknown platform, one missing architecture, a canceled browser return and a failed checksum. Each state must provide a safe next step. Test the published pages without a saved login, with a keyboard and at narrow screen widths.

Check social previews and the support, privacy and terms links. Hold a broken platform’s download until the verified file and the public response agree.

## Verification and release decision

Record final URLs, response statuses, checksums and observations on Windows, Mac and mobile.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
