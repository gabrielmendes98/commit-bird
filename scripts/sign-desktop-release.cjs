// Offline signing only. Run after the platform signing and package smoke tests.
// The app trusts the compiled public key, never a key advertised by a server.
const { createHash, createPrivateKey, createPublicKey, sign } = require("node:crypto");
const { createReadStream, readFileSync, writeFileSync } = require("node:fs");
const path = require("node:path");
const { strict: assert } = require("node:assert");

function publicHex(key) {
  const jwk = createPublicKey(key).export({ format: "jwk" });
  assert.equal(jwk.crv, "Ed25519", "Expected an Ed25519 release key");
  return Buffer.from(jwk.x, "base64url").toString("hex");
}

async function catalog(directory, config, key) {
  publicHex(key);
  const { version, sequence, expires, notes, withdrawn, targets } = config;
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  assert(Number.isSafeInteger(sequence) && sequence > 0);
  const now = Math.floor(Date.now() / 1000);
  assert(Number.isSafeInteger(expires) && expires > now && expires <= now + 31 * 86400);
  assert(typeof notes === "string" && notes.trim() && notes.length <= 2000);
  assert(typeof withdrawn === "boolean" && Array.isArray(targets));
  assert.equal(targets.length, new Set(targets).size);
  assert.equal(withdrawn, targets.length === 0);
  const assets = [];
  for (const target of targets) {
    assert(["windows-x86_64", "macos-aarch64", "macos-x86_64"].includes(target));
    const name = target === "windows-x86_64"
      ? "MeetingCopilot-" + version + "-Setup.exe"
      : "MeetingCopilot-" + version + "-" + target + ".zip";
    const hash = createHash("sha256");
    let bytes = 0;
    for await (const chunk of createReadStream(path.join(directory, name))) {
      bytes += chunk.length;
      assert(bytes <= 1024 ** 3);
      hash.update(chunk);
    }
    assert(bytes > 0);
    assets.push({ target, bytes, sha256: hash.digest("hex") });
  }
  const payload = JSON.stringify({ sequence, expires, version, withdrawn, notes, assets });
  return { payload, signature: sign(null, Buffer.from(payload), key).toString("hex") };
}

async function main() {
  const [file, pem] = process.argv.slice(2);
  assert(file && pem, "Usage: node scripts/sign-desktop-release.cjs release.json /secure/key.pem");
  const key = createPrivateKey(readFileSync(pem));
  const directory = path.dirname(file);
  const signed = await catalog(directory, JSON.parse(readFileSync(file, "utf8")), key);
  writeFileSync(path.join(directory, "desktop.json"), JSON.stringify(signed), { flag: "wx" });
  console.log("COPILOT_UPDATE_PUBLIC_KEY=" + publicHex(key));
}

if (require.main === module) main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
module.exports = { publicHex, catalog };
