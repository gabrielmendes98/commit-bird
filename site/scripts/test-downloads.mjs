// Render fixtures in isolated server bundles. Never write the site's release pin or public pages.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "vite";

const repo = "https://github.com/gabrielmendes98/meeting-copilot";
const pin = { version: "9.8.7", bytes: 14_444_000, sha256: "a".repeat(64) };

async function render(release, preview = false) {
    const outDir = await mkdtemp(path.join(tmpdir(), "commit-bird-downloads-"));
    try {
        await build({
            logLevel: "silent",
            build: { ssr: "src/entry-server.tsx", outDir, copyPublicDir: false },
            define: {
                "import.meta.env.VITE_DOWNLOAD_URL": JSON.stringify(preview ? "/preview.exe" : ""),
                "import.meta.env.VITE_DOWNLOAD_PREVIEW": JSON.stringify(String(preview)),
                "import.meta.env.VITE_DOWNLOAD_VERSION": '""',
                "import.meta.env.VITE_DOWNLOAD_BYTES": '""',
            },
            plugins: [
                {
                    name: "test-windows-release",
                    enforce: "pre",
                    load(id) {
                        if (id.endsWith("/windows-release.json")) return JSON.stringify(release);
                    },
                },
            ],
        });
        const entry = pathToFileURL(path.join(outDir, "entry-server.js"));
        const { head, html } = (await import(entry.href)).render();
        assert.match(head, /<title>Commit Bird \|/);
        assert.ok(head.includes('rel="canonical" href="https://commitbird.com/"'));
        assert.ok(
            head.includes('property="og:image" content="https://commitbird.com/commit-bird.png"'),
        );
        assert.ok(html.includes('alt="Commit Bird"'));
        assert.doesNotMatch(html, /Meeting Copilot|\bKite\b|checkout\.svg/i);
        assert.doesNotMatch(html, /\bCommitbird\b/);
        return html;
    } finally {
        await rm(outDir, { recursive: true, force: true });
    }
}

function checkLinks(html, url) {
    const links = [...html.matchAll(/<a href="([^"]+)" download=""/g)].map((m) => m[1]);
    assert.deepEqual(links, [url, url, url]);
    // The standard package includes neither the room helper nor unattended meetings.
    const text = html.replace(/<[^>]*>/g, " ").replace(/\s+/g, " ");
    assert.doesNotMatch(
        text,
        /voice rooms?|join (?:a |the )?room|send (?:a |an )?meeting agent|unattended meetings?/i,
    );
    assert.doesNotMatch(html, /\/tree\/rust-app\/rust/);
}

const source = await render({ version: null, bytes: null, sha256: null });
checkLinks(source, `${repo}/archive/refs/heads/main.zip`);
assert.doesNotMatch(source, /Signed installer|Unsigned preview/);
const signed = await render(pin);
checkLinks(signed, `${repo}/releases/download/v9.8.7/CommitBird-9.8.7-Setup.exe`);
assert.ok(signed.includes(`${repo}/releases/tag/v9.8.7`));
assert.match(signed, /v9\.8\.7 · 14\.4 MB · Signed installer/);
const preview = await render(pin, true);
checkLinks(preview, "/preview.exe");
assert.match(preview, /Unsigned preview/);
assert.doesNotMatch(preview, /Signed installer|v9\.8\.7|14\.4 MB/);
await assert.rejects(render({ ...pin, sha256: null }), /Invalid Windows release metadata/);
console.log("Download links, release metadata, source fallback and preview isolation passed.");
