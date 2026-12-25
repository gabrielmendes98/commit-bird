const test = require("node:test");
const assert = require("node:assert/strict");
const { generateKeyPairSync, createHash, sign } = require("node:crypto");
const { approvedAssets, publicFiles } = require("../scripts/connect-mac-release.cjs");
const { publicHex } = require("../scripts/sign-desktop-release.cjs");

const { privateKey } = generateKeyPairSync("ed25519");
const key = publicHex(privateKey);
const version = "1.2.3";
const now = 1700000000;
const reports = ["macos-aarch64", "macos-x86_64"].map(target => ({
  target, bytes: Buffer.byteLength(target), sha256: createHash("sha256").update(target).digest("hex"),
  version, notarized: true, cleanInstall: true, offlineLaunch: true,
}));
const assets = reports.map(({ target, bytes, sha256 }) => ({ target, bytes, sha256 }));
function catalog(overrides={}) {
  const payload = JSON.stringify({ version, expires: now + 1200, withdrawn: false, assets, ...overrides });
  return { payload, signature: sign(null, Buffer.from(payload), privateKey).toString("hex") };
}

test("website selects only independently tested targets in the signed catalog", () => {
  const envelope = catalog();
  const pin = approvedAssets(envelope, key, reports.toReversed(), now);
  assert.deepEqual(pin, { version, assets });
  assert.deepEqual(approvedAssets(envelope, key, reports.slice(1), now).assets, assets.slice(1));
  for (const entry of [
    { version: "3.2.1" }, { bytes: 42 }, { sha256: "e".repeat(64) },
    { notarized: false }, { cleanInstall: false }, { offlineLaunch: false },
    { target: "windows-x86_64" },
  ]) {
    assert.throws(() => approvedAssets(envelope, key, [{...reports[0], ...entry}], now));
  }
  assert.throws(() => approvedAssets(envelope, key, [reports[0],reports[0]], now));
  assert.throws(() => approvedAssets({...envelope, payload: envelope.payload + " "}, key, reports, now));
  for (const bad of [{ withdrawn: true }, { expires: now }, { assets: [] }]) {
    assert.throws(() => approvedAssets(catalog(bad), key, reports, now));
  }
});

test("anonymous Mac release downloads must match the installation reports byte for byte", async () => {
  const pin = approvedAssets(catalog(), key, reports, now);
  const files = assets.map(({ target, bytes, sha256 }) => {
    const name = "CommitBird-1.2.3-" + target + ".zip";
    return { name, state: "uploaded", size: bytes, digest: "sha256:" + sha256,
      browser_download_url: "https://github.com/gabrielmendes98/commit-bird/releases/download/v1.2.3/" + name };
  });
  function request(overrides={}, archive) {
    return async url => {
      if (url.startsWith("https://api.github.com/")) {
        return Response.json({ tag_name:"v1.2.3", draft:false, prerelease:false, body:"Notes",
          assets: files, ...overrides });
      }
      const i = files.findIndex(file => file.browser_download_url === url);
      assert.notEqual(i, -1);
      return archive ? archive(assets[i].target) : new Response(assets[i].target);
    };
  }
  await publicFiles(pin, request());
  for (const failure of [
    { draft:true }, { prerelease:true }, { body:" " }, { assets:files.slice(1) },
    { assets:[files[0], {...files[1], digest:""}] },
  ]) await assert.rejects(publicFiles(pin, request(failure)));
  await assert.rejects(publicFiles(pin, request({}, () => new Response(null, {status: 404}))));
  await assert.rejects(publicFiles(pin, request({}, str => new Response(str.toUpperCase()))));
  await assert.rejects(publicFiles(pin, request({}, str => new Response(str + "!"))));
});
