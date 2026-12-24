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

async function answer(request, sdk, onText, signal) {
  signal.throwIfAborted();
  const owned = !request.scratchDir;
  const folder = owned ? await fs.mkdtemp(path.join(os.tmpdir(), 'commit-bird-cursor-')) : await fs.realpath(request.scratchDir);
  if (!owned && (path.dirname(folder) !== await fs.realpath(os.tmpdir()) || !path.basename(folder).startsWith('commit-bird-cursor-') || (await fs.readdir(folder)).length)) {
    throw new Error('Invalid Cursor workspace.');
  }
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

module.exports = { answer, mergeText };
if (require.main === module) {
  // A pipe is asynchronous in Node. Flush all queued protocol frames before
  // exiting, even if the SDK started background timers.
  main().then(
    () => process.stdout.write('', () => process.exit(0)),
    () => process.stdout.write('', () => process.exit(1)),
  );
}
