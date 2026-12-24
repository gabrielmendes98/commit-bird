const test = require("node:test");
const assert = require("node:assert/strict");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { generateKeyPairSync, createHash, verify } = require("node:crypto");
const { mkdtempSync, writeFileSync, rmSync } = require("node:fs");
const { catalog, publicHex } = require("../scripts/sign-desktop-release.cjs");

test("each desktop build signs the exact bytes for its target", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "release-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const targets = ["macos-aarch64", "windows-x86_64", "macos-x86_64"];
  for (const target of targets) {
    const suffix = target === "windows-x86_64" ? "Setup.exe" : target + ".zip";
    writeFileSync(join(dir, "MeetingCopilot-1.2.3-" + suffix), target);
  }
  const input = {
    version: "1.2.3",
    sequence: 1,
    withdrawn: false,
    notes: "Notes with ünicode",
    expires: Math.floor(Date.now() / 1000) + 3600,
    targets,
  };
  assert.match(publicHex(privateKey), /^[\da-f]{64}$/);
  const { payload, signature } = await catalog(dir, input, privateKey);
  assert(verify(null, Buffer.from(payload), publicKey, Buffer.from(signature, "hex")));
  assert.deepEqual(JSON.parse(payload).assets, targets.map((target) => ({
    target,
    bytes: Buffer.byteLength(target),
    sha256: createHash("sha256").update(target).digest("hex"),
  })));
  for (const bad of [
    { version: "../unexpected" }, { sequence: 0 }, { expires: 1 },
    { targets: [] }, { targets: ["other"] }, { targets: [targets[0], targets[0]] },
    { withdrawn: true }, { notes: "  " },
  ]) {
    await assert.rejects(catalog(dir, { ...input, ...bad }, privateKey));
  }
  const withdrawal = await catalog(dir, { ...input, sequence: 2, withdrawn: true, targets: [] }, privateKey);
  assert.deepEqual(JSON.parse(withdrawal.payload).assets, []);
});
