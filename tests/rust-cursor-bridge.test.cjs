const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { randomUUID } = require('node:crypto');
const { answer, mergeText } = require('../scripts/cursor-bridge.cjs');

function fakeSdk(events, result, overrides = {}) {
  const record = { closed: 0, cancelled: 0 };
  const sdk = {
    JSONL_LOCAL_AGENT_STORE_FILES: {
      agents: 'agents.ndjson', runs: 'runs.ndjson', runEvents: 'run_events.ndjson', checkpoints: 'checkpoints.ndjson',
    },
    JsonlLocalAgentStore: class { constructor(folder) { record.store = folder; } },
    Agent: { async create(options) {
      record.options = options;
      return { async send(message) {
        record.message = message;
        return {
          async *stream() { for (const event of events) yield event; },
          async wait() { return result; },
          async cancel() { record.cancelled++; },
          ...overrides,
        };
      }, close() { record.closed++; } };
    } },
  };
  return { sdk, record };
}

const assistant = text => ({ type: 'assistant', message: { content: [{ type: 'text', text }] } });
const request = { apiKey: 'fake-key', model: 'composer-2.5', instructions: 'Reply.', text: 'Question?', images: [{ data: 'AA==', mimeType: 'image/png' }] };

test('merge accumulated snapshots and deltas without duplicate text', () => {
  assert.equal(mergeText('Hi', 'Hi there'), 'Hi there');
  assert.equal(mergeText('Hi there', 'Hi'), 'Hi there');
  assert.equal(mergeText('Hi', ' there'), 'Hi there');
});

test('SDK receives the selected model, images and isolated context; stream and cleanup match the original', async () => {
  const { sdk, record } = fakeSdk([assistant('Hi'), assistant('Hi there'), { type: 'tool_use' }], { status: 'success', result: 'Hi there!' });
  const updates = [];
  const result = await answer(request, sdk, text => updates.push(text), new AbortController().signal);
  assert.deepEqual(updates, ['Hi', 'Hi there', 'Hi there!']);
  assert.equal(result, 'Hi there!');
  assert.equal(record.options.apiKey, 'fake-key');
  assert.deepEqual(record.options.model, { id: 'composer-2.5', params: [{ id: 'fast', value: 'true' }] });
  assert.deepEqual(record.options.local.settingSources, []);
  assert.equal(record.options.local.sandboxOptions.enabled, true);
  assert.deepEqual(record.message.images, request.images);
  assert.match(record.message.text, /Question\?/);
  assert.equal(record.closed, 1);
  await assert.rejects(fs.stat(record.options.local.cwd), { code: 'ENOENT' });
});

test('failed and cancelled runs close their SDK agent and remove temporary context', async () => {
  const failed = fakeSdk([], { status: 'error' });
  await assert.rejects(answer(request, failed.sdk, () => {}, new AbortController().signal), /Cursor agent run failed/);
  assert.equal(failed.record.closed, 1);
  await assert.rejects(fs.stat(failed.record.store), { code: 'ENOENT' });

  const controller = new AbortController();
  const cancelled = fakeSdk([assistant('partial'), assistant('ignored')], { status: 'success', result: 'ignored' });
  await assert.rejects(answer(request, cancelled.sdk, () => controller.abort(), controller.signal), { name: 'AbortError' });
  assert.equal(cancelled.record.cancelled, 1);
  assert.equal(cancelled.record.closed, 1);
  await assert.rejects(fs.stat(cancelled.record.options.local.cwd), { code: 'ENOENT' });
});

test('the Rust parent can own a private workspace and arbitrary directories are rejected', async () => {
  const id = randomUUID();
  const parent = path.join(os.tmpdir(), 'commit-bird-capture-' + id);
  const scratch = path.join(parent, 'cursor');
  await fs.mkdir(parent, { mode: 0o700 });
  try {
    const { sdk, record } = fakeSdk([], { status: 'success', result: 'OK' });
    await fs.mkdir(scratch, { mode: 0o700 });
    const run = () => answer({ ...request, scratchDir: scratch }, sdk, () => {}, new AbortController().signal);
    await assert.rejects(run(), /Invalid Cursor workspace/);
    await fs.writeFile(path.join(parent, '.commit-bird-capture-v1'), id + '/cursor', { mode: 0o600 });
    const saved = path.join(scratch, 'unrelated.txt');
    await fs.writeFile(saved, 'keep');
    await assert.rejects(run(), /Invalid Cursor workspace/);
    assert.equal(await fs.readFile(saved, 'utf8'), 'keep');
    await fs.unlink(saved);
    assert.equal(record.options, undefined);
    assert.equal(await answer({ ...request, scratchDir: scratch }, sdk, () => {}, new AbortController().signal), 'OK');
    assert.equal(path.dirname(record.options.local.cwd), await fs.realpath(scratch));
    // The parent retains ownership until the SDK process exits.
    assert.ok(await fs.stat(scratch));
    await assert.rejects(answer({ ...request, scratchDir: os.tmpdir() }, sdk, () => {}, new AbortController().signal), /Invalid Cursor workspace/);
  } finally {
    await fs.rm(parent, { recursive: true, force: true });
  }
});

test('the SDK cannot introduce untracked meeting files without a matching cleanup change', async () => {
  const { sdk, record } = fakeSdk([], { status: 'success', result: 'OK' });
  const rust = await fs.readFile(path.resolve(__dirname, '../rust/crates/core/src/capture_temp.rs'), 'utf8');
  const declaration = rust.match(/const CURSOR_FILES:[^=]+=\s*(\[[^\]]+\])/);
  assert.deepEqual(JSON.parse(declaration[1]), Object.values(sdk.JSONL_LOCAL_AGENT_STORE_FILES).sort());
  for (const layout of [undefined, { ...sdk.JSONL_LOCAL_AGENT_STORE_FILES, runs: 'another.ndjson' },
    { ...sdk.JSONL_LOCAL_AGENT_STORE_FILES, images: 'screen.png' }]) {
    const changed = { ...sdk, JSONL_LOCAL_AGENT_STORE_FILES: layout };
    await assert.rejects(answer(request, changed, () => {}, new AbortController().signal), /Unsupported Cursor store layout/);
    assert.equal(record.options, undefined);
  }
});
