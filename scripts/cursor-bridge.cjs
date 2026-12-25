// The optional Cursor SDK has a Node API. Keep its runtime isolated from the Rust desktop app.
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');

function assistantText(event) {
  if (event.type !== 'assistant') return '';
  return event.message.content.filter(block => block.type === 'text').map(block => block.text).join('');
}

function mergeText(full, piece) {
  if (!piece || full.startsWith(piece)) return full;
  return piece.startsWith(full) ? piece : full + piece;
}

// The Rust owner can remove these four files even after a desktop crash.
// Stop before sending anything if a new SDK changes the on-disk layout.
function checkStoreLayout(sdk) {
  const expected = ['agents.ndjson', 'checkpoints.ndjson', 'run_events.ndjson', 'runs.ndjson'];
  const files = Object.values(sdk.JSONL_LOCAL_AGENT_STORE_FILES ?? {}).sort();
  if (files.length !== expected.length || files.some((file, index) => file !== expected[index])) {
    throw new Error('Unsupported Cursor store layout.');
  }
}

async function parentWorkspace(scratch) {
  const folder = await fs.realpath(scratch);
  const parent = path.dirname(folder);
  const capture = /^commit-bird-capture-[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
  if (path.basename(folder) !== 'cursor' || path.dirname(parent) !== await fs.realpath(os.tmpdir()) ||
      !capture.test(path.basename(parent))) throw new Error('Invalid Cursor workspace.');
  // The parent holds the file lock. Inspect directory entries only.
  const entries = await fs.readdir(parent, { withFileTypes: true });
  if (!entries.some(entry => entry.name === '.commit-bird-capture-v1' && entry.isFile()) ||
      (await fs.readdir(folder)).length) throw new Error('Invalid Cursor workspace.');
  return folder;
}

async function answer(request, sdk, onText, signal) {
  signal.throwIfAborted();
  checkStoreLayout(sdk);
  const owned = !request.scratchDir;
  const folder = owned ? await fs.mkdtemp(path.join(os.tmpdir(), 'commit-bird-cursor-')) : await parentWorkspace(request.scratchDir);
  let agent;
  let stop;
  try {
    const workspace = path.join(folder, 'workspace');
    await fs.mkdir(workspace, { mode: 0o700 });
    const store = new sdk.JsonlLocalAgentStore(path.join(folder, 'state'));
    agent = await sdk.Agent.create({
      apiKey: request.apiKey,
      model: { id: request.model, params: request.model === 'composer-2.5' ? [{ id: 'fast', value: 'true' }] : [] },
      local: { cwd: workspace, store, settingSources: [], sandboxOptions: { enabled: true } },
      mcpServers: {},
    });
    signal.throwIfAborted();
    const instructions = `${request.instructions}\n\nAnswer using the supplied context. Do not open files, execute commands or invoke tools.`;
    const text = request.text ? `${instructions}\n\n${request.text}` : instructions;
    const run = await agent.send(request.images?.length ? { text, images: request.images } : text);
    stop = () => { void Promise.resolve().then(() => run.cancel()).catch(() => {}); };
    signal.addEventListener('abort', stop, { once: true });
    if (signal.aborted) stop();
    signal.throwIfAborted();
    let full = '';
    for await (const event of run.stream()) {
      signal.throwIfAborted();
      const next = mergeText(full, assistantText(event));
      if (next !== full) {
        full = next;
        onText(full);
      }
    }
    const result = await run.wait();
    signal.throwIfAborted();
    if (result.status === 'error') throw new Error('Cursor agent run failed.');
    const final = result.result?.trim() ?? '';
    if (final && final.length > full.length) {
      full = final;
      onText(full);
    }
    return full.trim();
  } finally {
    if (stop) signal.removeEventListener('abort', stop);
    try {
      if (agent) await agent.close();
    } finally {
      if (owned) await fs.rm(folder, { recursive: true, force: true });
    }
  }
}

async function main() {
  const emit = value => process.stdout.write(`COMMIT_BIRD_CURSOR ${JSON.stringify(value)}\n`);
  // The SDK may log initialization messages. Keep them off the response protocol.
  console.log = console.info = (...args) => console.error(...args);
  const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  const controller = new AbortController();
  const stop = () => controller.abort();
  let request;
  let resolveRequest;
  const received = new Promise(resolve => { resolveRequest = resolve; });
  input.on('line', line => {
    if (request) {
      stop();
      return;
    }
    try {
      request = JSON.parse(line);
      resolveRequest(request);
    } catch {
      resolveRequest(null);
    }
  });
  input.once('close', () => { stop(); resolveRequest(null); });
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);
  try {
    const params = await received;
    if (!params?.apiKey || typeof params.model !== 'string' || typeof params.instructions !== 'string') {
      emit({ type: 'error', text: 'Invalid Cursor request.' });
      return;
    }
    let sdk;
    try { sdk = require('@cursor/sdk'); }
    catch { emit({ type: 'error', text: 'The Cursor SDK could not be loaded. Reinstall the Cursor helper.' }); return; }
    const result = await answer(params, sdk, text => emit({ type: 'text', text }), controller.signal);
    emit({ type: 'done', text: result });
  } catch {
    emit({ type: 'error', text: controller.signal.aborted ? 'Request was aborted.' : 'The Cursor agent failed. Check your Cursor API key, model and connection.' });
  } finally {
    input.close();
    process.stdin.destroy();
    process.removeListener('SIGINT', stop);
    process.removeListener('SIGTERM', stop);
  }
}

module.exports = { answer, mergeText, checkStoreLayout };
if (require.main === module) {
  // A pipe is asynchronous in Node. Flush all queued protocol frames before
  // exiting, even if the SDK started background timers.
  main().then(
    () => process.stdout.write('', () => process.exit(0)),
    () => process.stdout.write('', () => process.exit(1)),
  );
}
