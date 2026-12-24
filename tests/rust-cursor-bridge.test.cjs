const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { answer, mergeText } = require('../scripts/cursor-bridge.cjs');

function fakeSdk(events, result, overrides = {}) {
  const record = { closed: 0, cancelled: 0 };
  const sdk = {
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
  const scratch = await fs.mkdtemp(path.join(os.tmpdir(), 'commit-bird-cursor-'));
  try {
    const { sdk, record } = fakeSdk([], { status: 'success', result: 'OK' });
    assert.equal(await answer({ ...request, scratchDir: scratch }, sdk, () => {}, new AbortController().signal), 'OK');
    assert.equal(path.dirname(record.options.local.cwd), await fs.realpath(scratch));
    // The parent retains ownership until the SDK process exits.
    assert.ok(await fs.stat(scratch));
    await assert.rejects(answer({ ...request, scratchDir: os.tmpdir() }, sdk, () => {}, new AbortController().signal), /Invalid Cursor workspace/);
  } finally {
    await fs.rm(scratch, { recursive: true, force: true });
  }
});
