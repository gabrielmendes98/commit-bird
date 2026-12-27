// Render fixtures in isolated server bundles. Never write the site's release pin or public pages.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "vite";

// Overwrite only this fixture process's environment before Vite loads the site.
// The same sentinel catches accidental inclusion of any of these private values.
const sentinel = "cb-private-" + randomUUID();
const privateNames = [
    "BIRD_DATABASE_URL",
    "BIRD_SUPABASE_SECRET_KEY",
    "BIRD_SPEECH_KEY",
    "PGPASSWORD",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GROQ_API_KEY",
    "AGENT_API_KEY",
    "STT_PROVIDER_API_KEY",
    "COMMIT_BIRD_SIGNING_IDENTITY",
    "COMMIT_BIRD_CERT_SHA1",
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "STRIPE_SECRET_KEY",
    "STRIPE_WEBHOOK_SECRET",
    "RAILWAY_TOKEN",
];
for (const name of privateNames) process.env[name] = sentinel + "-" + name;

function checkPrivateValues(contents) {
    const bytes = Buffer.from(contents);
    if (bytes.includes(sentinel)) throw new Error("Private build setting found in site output");
}

function checkBundle(result) {
    for (const { output } of [result].flat()) {
        for (const entry of output) {
            checkPrivateValues(entry.fileName);
            checkPrivateValues(entry.type === "chunk" ? entry.code : entry.source);
        }
    }
}

// Exercise both text and binary detections. Never include a matching value in diagnostics.
for (const fixture of [sentinel, Buffer.from("prefix-" + sentinel)]) {
    assert.throws(() => checkPrivateValues(fixture), {
        message: "Private build setting found in site output",
    });
}
const privateSettingsCheck = {
    name: "check-private-settings",
    configResolved(config) {
        if (privateNames.some((name) => Object.hasOwn(config.env, name))) {
            throw new Error("Private build setting exposed to browser code");
        }
    },
};
checkBundle(
    await build({
        logLevel: "silent",
        build: { write: false },
        plugins: [privateSettingsCheck],
    }),
);

const repo = "https://github.com/gabrielmendes98/commit-bird";
const pin = { version: "9.8.7", bytes: 14_444_000, sha256: "a".repeat(64) };

const mac = {
    version: "9.8.7",
    assets: [
        { target: "macos-aarch64", bytes: 25600000, sha256: "b".repeat(64) },
        { target: "macos-x86_64", bytes: 27400000, sha256: "c".repeat(64) },
    ],
};
async function render(
    release,
    preview = false,
    apple = { version: null, assets: [] },
    override = preview ? "/preview.exe" : "",
    account = "",
) {
    const outDir = await mkdtemp(path.join(tmpdir(), "commit-bird-downloads-"));
    try {
        const server = await build({
            logLevel: "silent",
            build: { ssr: "src/entry-server.tsx", outDir, copyPublicDir: false },
            define: {
                "import.meta.env.VITE_DOWNLOAD_URL": JSON.stringify(override),
                "import.meta.env.VITE_ACCOUNT_URL": JSON.stringify(account),
                "import.meta.env.VITE_DOWNLOAD_PREVIEW": JSON.stringify(String(preview)),
                "import.meta.env.VITE_DOWNLOAD_VERSION": '""',
                "import.meta.env.VITE_DOWNLOAD_BYTES": '""',
            },
            plugins: [
                privateSettingsCheck,
                {
                    name: "test-windows-release",
                    enforce: "pre",
                    load(id) {
                        if (id.endsWith("/windows-release.json")) return JSON.stringify(release);
                        if (id.endsWith("/mac-release.json")) return JSON.stringify(apple);
                    },
                },
            ],
        });
        checkBundle(server);
        const entry = pathToFileURL(path.join(outDir, "entry-server.js"));
        const { head, html } = (await import(entry.href)).render();
        checkPrivateValues(head);
        checkPrivateValues(html);
        assert.match(head, /<title>Commit Bird \|/);
        assert.ok(head.includes('rel="canonical" href="https://commitbird.com/"'));
        assert.ok(
            head.includes('property="og:image" content="https://commitbird.com/commit-bird.png"'),
        );
        assert.ok(html.includes('alt="Commit Bird"'));
        assert.doesNotMatch(html, /checkout\.svg/i);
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
assert.doesNotMatch(source, /Signed installer|Unsigned preview|Paste your API key/);
assert.match(source, /Code changes require your own eligible Claude Code or Codex subscription/);
assert.match(source, /Transcription alone needs no coding subscription/);
assert.match(source, /Short audio clips go to Commit Bird and its speech provider/);
assert.match(source, /Your question then goes to Commit Bird and its AI provider/);
const signed = await render(pin);
checkLinks(signed, `${repo}/releases/download/v9.8.7/CommitBird-9.8.7-Setup.exe`);
assert.ok(signed.includes(`${repo}/releases/tag/v9.8.7`));
assert.match(signed, /v9\.8\.7 · 14\.4 MB · Signed installer/);
assert.ok(signed.includes(pin.sha256));
assert.doesNotMatch(source, /data-mac=|rust-app branch/);
assert.match(source, /href="#platforms"/);
const both = await render(pin, false, mac);
for (const item of mac.assets) {
    assert.ok(
        both.includes(`${repo}/releases/download/v9.8.7/CommitBird-9.8.7-${item.target}.zip`),
    );
    assert.ok(both.includes(item.sha256));
    assert.ok(both.includes((item.bytes / 1000000).toFixed(1) + " MB"));
}
assert.match(both, /Apple silicon/);
assert.match(both, /Intel/);
const onlyApple = await render(pin, false, { version: mac.version, assets: [mac.assets[0]] });
assert.doesNotMatch(onlyApple, /macos-x86_64/);
for (const invalid of [
    [mac.assets[0], mac.assets[0]],
    [{ ...mac.assets[0], sha256: null }],
    [{ ...mac.assets[0], target: "win32" }],
    [],
]) {
    await assert.rejects(
        render(pin, false, { version: mac.version, assets: invalid }),
        /Invalid macOS release metadata/,
    );
}
const unconfigured = await render(pin, true, mac, "");
checkLinks(unconfigured, `${repo}/archive/refs/heads/main.zip`);
assert.doesNotMatch(unconfigured, /data-mac=|Signed installer|v9\.8\.7/);
const preview = await render(pin, true, mac);
checkLinks(preview, "/preview.exe");
assert.match(preview, /Unsigned preview/);
assert.doesNotMatch(preview, /data-mac=|Signed installer|v9\.8\.7|14\.4 MB/);
await assert.rejects(render({ ...pin, sha256: null }), /Invalid Windows release metadata/);
// Without an account service the page has no link that leads nowhere.
assert.doesNotMatch(source, />(?:Sign in|Choose a plan|Manage billing|Support)</);
const none = { version: null, assets: [] };
const signIn = await render(pin, false, none, "", "https://account.example");
assert.deepEqual(
    [...signIn.matchAll(/<a href="(https:\/\/account\.example[^"]*)"[^>]*>([^<]*)</g)].map((m) => [
        m[2],
        m[1],
    ]),
    [
        ["Sign in", "https://account.example/account"],
        ["Choose a plan", "https://account.example/account#plans"],
        ["Manage billing", "https://account.example/account"],
    ],
);
assert.doesNotMatch(signIn, />Support</);
for (const invalid of [
    "http://account.example",
    "account.example",
    "https://account.example/staging",
    "https://user@account.example",
    "https://account.example?next=elsewhere",
    "javascript:alert(1)",
]) {
    await assert.rejects(render(pin, false, none, "", invalid), /VITE_ACCOUNT_URL must be/);
}
// Exercise the same TypeScript helper as the progressive download links.
const bundle = await build({
    configFile: false,
    logLevel: "silent",
    build: { ssr: "src/lib/platform.ts", write: false },
});
const { output } = Array.isArray(bundle) ? bundle[0] : bundle;
const { downloadPanel } = await import(
    "data:text/javascript;base64," + Buffer.from(output[0].code).toString("base64")
);
const win = { platform: "Win32", userAgent: "Windows NT 10.0; Win64; x64" };
const apple = { platform: "MacIntel", userAgent: "Macintosh; Intel Mac OS X 10_15_7" };
assert.equal(downloadPanel(win), "#download");
assert.equal(downloadPanel(apple), "#mac-setup");
for (const device of [
    {},
    { platform: "Linux", userAgent: "Linux x86_64" },
    { ...apple, maxTouchPoints: 5 },
    { ...win, userAgent: "Windows NT 10.0; ARM64" },
    { ...win, userAgent: "Windows NT 10.0; x86" },
    { ...win, userAgentData: { mobile: true } },
    { ...win, userAgent: apple.userAgent },
    { ...apple, userAgentData: { platform: "Windows" } },
])
    assert.equal(downloadPanel(device), "#platforms");
console.log("Account links appear only with an HTTPS account service.");
console.log("Private settings excluded from client assets, server bundles and rendered pages.");
console.log(
    "Windows and Mac downloads, metadata, platform selection, fallback and preview isolation passed.",
);
