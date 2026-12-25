// For disposable CI previews only. Inspect the complete Mac app and the
// Windows installer inputs before compression, then the finished setup.
const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const names = [
  "BIRD_DATABASE_URL", "BIRD_SUPABASE_SECRET_KEY", "BIRD_SPEECH_KEY", "PGPASSWORD",
  "AGENT_API_KEY", "STT_PROVIDER_API_KEY", "OPENAI_API_KEY", "ANTHROPIC_API_KEY",
  "GROQ_API_KEY", "CURSOR_API_KEY", "CODEX_API_KEY", "GH_TOKEN", "GITHUB_TOKEN",
  "COMMIT_BIRD_CERT_SHA1", "COMMIT_BIRD_SIGNING_IDENTITY", "CSC_KEY_PASSWORD",
  "APPLE_APP_SPECIFIC_PASSWORD", "APPLE_API_KEY", "CSC_LINK", "CSC_NAME",
  "STRIPE_SECRET_KEY", "STRIPE_WEBHOOK_SECRET", "RAILWAY_TOKEN",
];

function seedPreview(env) {
  const marker = "cb-private-" + randomUUID();
  for (const name of names) env[name] = marker;
  return marker;
}

// Never print the path, matching bytes or marker. A path itself may be private.
function scanPreview(inputs, marker) {
  if (!marker || !inputs.length) throw new Error("Expected preview inputs and a private marker.");
  const needles = [Buffer.from(marker), Buffer.from(marker, "utf16le")];
  const overlap = Math.max(...needles.map(b => b.length)) - 1;
  const buffer = Buffer.alloc(256 * 1024 + overlap);
  let files = 0;

  function visit(file) {
    const name = path.basename(file);
    if (name.includes(marker) || /^(?:\.env(?:\..*)?|\.git|\.npmrc|\.netrc|credentials\.json|id_rsa|id_ed25519|.*\.(?:key|p8|p12|pfx|keychain-db))$/i.test(name)) {
      throw new Error("Private configuration in desktop preview.");
    }
    const info = fs.lstatSync(file);
    if (info.isDirectory()) {
      for (const entry of fs.readdirSync(file)) visit(path.join(file, entry));
      return;
    }
    if (!info.isFile()) throw new Error("Unexpected link or special file in desktop preview.");
    const fd = fs.openSync(file, "r");
    try {
      let retained = 0;
      for (;;) {
        const read = fs.readSync(fd, buffer, retained, buffer.length - retained, null);
        if (!read) break;
        const block = buffer.subarray(0, retained + read);
        if (needles.some(needle => block.includes(needle))) throw new Error("Private marker in desktop preview.");
        retained = Math.min(overlap, block.length);
        block.copy(buffer, 0, block.length - retained);
      }
      files++;
    } finally {
      fs.closeSync(fd);
    }
  }

  try {
    for (const file of inputs) visit(file);
  } catch (error) {
    // Filesystem errors can include a private path in their message.
    if (error.code) throw new Error("Could not inspect desktop preview.");
    throw error;
  }
  if (!files) throw new Error("Empty desktop preview.");
  return files;
}

module.exports = { seedPreview, scanPreview };
