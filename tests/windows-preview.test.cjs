const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { seedPreview, scanPreview } = require("../scripts/check-windows-preview.cjs");

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "commit-bird-preview-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const folder = path.join(root, "cursor-helper", "node_modules", "@cursor", "sdk");
  fs.mkdirSync(folder, { recursive: true });
  fs.writeFileSync(path.join(root, "commit-bird.exe"), Buffer.from([0x4d, 0x5a, 1, 0]));
  fs.writeFileSync(path.join(root, "commit-bird.ico"), "icon");
  const entry = path.join(folder, "index.js");
  fs.writeFileSync(entry, "no private content");
  return { root, folder, entry };
}

test("each preview seeds fresh placeholders in its own packaging process", () => {
  const env = { PATH: "keep", AGENT_API_KEY: "old" };
  const marker = seedPreview(env);
  assert.match(marker, /^cb-private-[a-f0-9-]{36}$/);
  assert.notEqual(seedPreview({}), marker);
  assert.equal(env.PATH, "keep");
  for (const name of [
    "BIRD_DATABASE_URL", "BIRD_SPEECH_KEY", "BIRD_SUPABASE_SECRET_KEY", "AGENT_API_KEY",
    "STT_PROVIDER_API_KEY", "OPENAI_API_KEY", "GROQ_API_KEY", "CURSOR_API_KEY", "ANTHROPIC_API_KEY",
    "CODEX_API_KEY", "GITHUB_TOKEN", "GH_TOKEN", "STRIPE_SECRET_KEY", "STRIPE_WEBHOOK_SECRET",
    "PGPASSWORD", "RAILWAY_TOKEN",
    "COMMIT_BIRD_CERT_SHA1",
    "COMMIT_BIRD_SIGNING_IDENTITY",
    "CSC_KEY_PASSWORD",
  ]) assert.equal(env[name], marker, name);
});

test("a private marker split across binary reads stops packaging without echoing it", t => {
  const { root, entry } = fixture(t);
  const marker = seedPreview({});
  assert.equal(scanPreview([root], marker), 3);
  for (const encoding of ["utf8", "utf16le"]) {
    const value = Buffer.from(marker, encoding);
    for (const padding of [0, 256 * 1024 + marker.length, 512 * 1024 + 1]) {
      fs.writeFileSync(entry, Buffer.concat([Buffer.alloc(padding), value]));
      assert.throws(() => scanPreview([root], marker), { message: "Private marker in Windows preview." });
    }
  }
  fs.writeFileSync(entry, marker.slice(0, -1));
  assert.equal(scanPreview([root], marker), 3);
});

test("credentials, unexpected links and empty previews fail closed", t => {
  const { folder } = fixture(t);
  const marker = seedPreview({});
  for (const name of [".env.production", ".env", ".npmrc", "identity.PFX", "private.key", marker]) {
    const file = path.join(folder, name);
    fs.writeFileSync(file, "unrelated");
    assert.throws(() => scanPreview([folder], marker), { message: "Private configuration in Windows preview." });
    fs.unlinkSync(file);
  }
  const empty = path.join(folder, "empty");
  fs.mkdirSync(empty);
  assert.throws(() => scanPreview([empty], marker), /Empty Windows preview/);
  const link = path.join(folder, "linked");
  fs.symlinkSync(empty, link, process.platform === "win32" ? "junction" : "dir");
  assert.throws(() => scanPreview([folder], marker), /Unexpected link/);
});

test("the payload scan covers each NSIS file source before compression", () => {
  const read = name => fs.readFileSync(path.join(__dirname, "..", "scripts", name), "utf8").replaceAll("\r", "");
  const installer = read("commit-bird.nsi");
  assert.deepEqual(installer.split("\n").map(line => line.trim()).filter(line => /^file\s/i.test(line)), [
    'File "/oname=commit-bird.exe" "${APP}"',
    'File "/oname=commit-bird.ico" "${ICON}"',
    'File /r "${CURSOR_HELPER}\\*.*"',
  ]);
  const code = read("package-windows.cjs");
  assert.match(code, /signed && verify/);
  let offset = -1;
  for (const step of ["seedPreview(process.env)", '"build", "--locked"', "stageCursorHelper(cursor)",
    "scanPreview([app, icon, cursor], marker)", '"makensis.exe"', "scanPreview([setup], marker)",
    "renameSync(setup, output)", 'appendFileSync(process.env.GITHUB_OUTPUT, "version="']) {
    const next = code.indexOf(step);
    assert(next > offset, step);
    offset = next;
  }
});
