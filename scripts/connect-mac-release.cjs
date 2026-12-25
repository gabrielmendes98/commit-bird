// Run after notarization and the clean-Mac install tests. No publishing or GitHub token.
const { strict: assert } = require("node:assert");
const { createHash, createPublicKey, verify } = require("node:crypto");
const { readFileSync, writeFileSync } = require("node:fs");
const { resolve } = require("node:path");

const repository = "gabrielmendes98/commit-bird";
const platforms = ["macos-aarch64", "macos-x86_64"];

function approvedAssets(envelope, publicHex, reports, now) {
  assert.match(publicHex, /^[0-9a-f]{64}$/, "Provide the desktop release public key");
  const key = createPublicKey({
    format: "jwk",
    key: { kty: "OKP", crv: "Ed25519", x: Buffer.from(publicHex, "hex").toString("base64url") },
  });
  const { payload, signature } = envelope;
  assert.equal(typeof payload, "string");
  assert.match(signature, /^[0-9a-f]{128}$/);
  assert(verify(null, Buffer.from(payload), key, Buffer.from(signature, "hex")), "Unverified catalog");
  const release = JSON.parse(payload);
  const { version, expires, withdrawn, assets } = release;
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  assert.equal(withdrawn, false, "Release withdrawn");
  assert(Number.isSafeInteger(expires) && expires > now && expires <= now + 31 * 86400, "Invalid catalog expiry");
  assert(Array.isArray(assets));
  assert(Array.isArray(reports) && reports.length >= 1 && reports.length <= 2);
  const seen = new Set();
  const verified = reports.map(report => {
    const { target, bytes, sha256 } = report;
    assert(platforms.includes(target) && !seen.has(target), "Unexpected or duplicate platform");
    seen.add(target);
    assert.equal(report.version, version);
    assert.equal(report.notarized, true, "Missing notarization check");
    assert.equal(report.cleanInstall, true, "Missing clean install check");
    assert.equal(report.offlineLaunch, true, "Missing offline launch check");
    assert(Number.isSafeInteger(bytes) && bytes > 0 && bytes <= 1024 ** 3);
    assert.match(sha256, /^[a-f0-9]{64}$/);
    const entries = assets.filter(asset => asset.target === target);
    assert.equal(entries.length, 1, "Expected one signed asset");
    assert.equal(entries[0].bytes, bytes);
    assert.equal(entries[0].sha256, sha256);
    return { target, bytes, sha256 };
  });
  return { version, assets: verified.sort((a,b) => platforms.indexOf(a.target) - platforms.indexOf(b.target)) };
}

async function publicFiles(pin, request = fetch) {
  const tag = "v" + pin.version;
  const meta = await request(`https://api.github.com/repos/${repository}/releases/tags/${tag}`, {
    signal: AbortSignal.timeout(30000),
  });
  assert.equal(meta.status, 200, "Release is not publicly readable");
  const release = await meta.json();
  assert.equal(release.tag_name, tag);
  assert.equal(release.draft, false);
  assert.equal(release.prerelease, false);
  assert(typeof release.body === "string" && release.body.trim(), "Release notes missing");
  for (const { target, bytes, sha256 } of pin.assets) {
    const name = `CommitBird-${pin.version}-${target}.zip`;
    const url = `https://github.com/${repository}/releases/download/${tag}/${name}`;
    const files = release.assets.filter(asset => asset.name === name);
    assert.equal(files.length, 1, "Expected one public archive for " + target);
    const file = files[0];
    assert.equal(file.state, "uploaded");
    assert.equal(file.browser_download_url, url);
    assert.equal(file.size, bytes);
    assert.equal(file.digest, "sha256:" + sha256);
    const response = await request(url, { signal: AbortSignal.timeout(300000) });
    assert.equal(response.status, 200, "Archive is not publicly readable");
    const hash = createHash("sha256");
    let total = 0;
    for await (const chunk of response.body) {
      total += chunk.byteLength;
      assert(total <= bytes, "Archive larger than the tested file");
      hash.update(chunk);
    }
    assert.equal(total, bytes);
    assert.equal(hash.digest("hex"), sha256, "Public archive differs from the tested file");
  }
}

async function main() {
  const [catalog, ...files] = process.argv.slice(2);
  assert(catalog && files.length, "Provide desktop.json and the tested Mac reports");
  const read = file => JSON.parse(readFileSync(file, "utf8"));
  const pin = approvedAssets(read(catalog), process.env.COMMIT_BIRD_UPDATE_PUBLIC_KEY,
    files.map(read), Math.floor(Date.now() / 1000));
  await publicFiles(pin);
  const path = resolve(__dirname, "../site/src/content/mac-release.json");
  writeFileSync(path, JSON.stringify(pin, null, 4) + "\n");
  console.log("Verified Mac downloads for " + pin.version + ". Review the website metadata before building.");
}

if (require.main === module) main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
module.exports = { approvedAssets, publicFiles };
