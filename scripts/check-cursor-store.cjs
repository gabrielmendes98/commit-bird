// Offline packaging probe. Exercise the installed SDK's storage adapter only.
// Never create an agent, enter an account or make a provider request.
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { createRequire } = require("node:module");

async function check() {
  const packaged = process.argv[2];
  const bridge = packaged ? path.resolve(packaged, "bridge.cjs") : path.join(__dirname, "cursor-bridge.cjs");
  const load = createRequire(bridge);
  if (packaged) {
    const sdkFolder = await fs.realpath(path.resolve(packaged, "node_modules", "@cursor", "sdk"));
    const relative = path.relative(sdkFolder, await fs.realpath(load.resolve("@cursor/sdk")));
    assert(!path.isAbsolute(relative) && !relative.startsWith(".."), "SDK resolved outside the packaged helper");
  }
  const sdk = load("@cursor/sdk");
  assert.equal(typeof sdk.Agent.create, "function");
  load(bridge).checkStoreLayout(sdk);

  const root = await fs.mkdtemp(path.join(os.tmpdir(), "commit-bird-sdk-check-"));
  try {
    const state = path.join(root, "state");
    const store = new sdk.JsonlLocalAgentStore(state);
    const agentId = "synthetic-agent";
    const runId = "synthetic-run";
    const times = { createdAt: 1, updatedAt: 1 };
    await store.agents.create({ agent: { agentId, cwd: root, status: "idle", ...times } });
    await store.runs.create({ run: { agentId, runId, turnNumber: 1, status: "finished", ...times } });
    await store.runEvents.append({ runId, eventType: "sample", payload: { text: "synthetic" } });
    const ref = { agentId, blobId: "synthetic-blob" };
    const data = Buffer.from("synthetic checkpoint");
    await store.checkpoints.create({ ...ref, data });
    assert.deepEqual(Buffer.from(await store.checkpoints.get(ref)), data);
    const entries = await fs.readdir(state, { withFileTypes: true });
    assert(entries.every(entry => entry.isFile()), "Unexpected directory or link in SDK store");
    assert.deepEqual(entries.map(entry => entry.name).sort(), Object.values(sdk.JSONL_LOCAL_AGENT_STORE_FILES).sort());
    console.log("Verified Cursor SDK store layout with", entries.length, "synthetic files");
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
}

check().catch(() => {
  console.error("The Cursor SDK failed the offline storage check.");
  process.exitCode = 1;
});
