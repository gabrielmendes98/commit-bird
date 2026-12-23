// Offline comparison using synthetic documents, the compiled Electron extractor
// and the same Rust code shipped in the application. Excludes compilation time.
const { execFileSync } = require('node:child_process');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { performance } = require('node:perf_hooks');
const JSZip = require('jszip');

const root = path.resolve(__dirname, '..');
const runs = 100;

async function main() {
  const { extractContextDocument } = require('../dist/context-extraction.js');
  const folder = await fs.mkdtemp(path.join(os.tmpdir(), 'copilot-benchmark-'));
  try {
    const line = 'Meeting decision: complete validation before the release.';
    const plain = path.join(folder, 'context.txt');
    await fs.writeFile(plain, Array(1800).fill(line).join('\n'));
    const docx = path.join(folder, 'context.docx');
    const zip = new JSZip();
    zip.file('word/document.xml', `<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${Array(1800).fill(`<w:p><w:r><w:t>${line}</w:t></w:r></w:p>`).join('')}</w:body></w:document>`);
    await fs.writeFile(docx, await zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE' }));

    for (const file of [plain, docx]) {
      const expected = await extractContextDocument(file);
      for (let i = 0; i < 5; i++) await extractContextDocument(file);
      const times = [];
      for (let i = 0; i < runs; i++) {
        const start = performance.now();
        const text = await extractContextDocument(file);
        times.push(performance.now() - start);
        if (text !== expected) throw new Error('Extractor returned inconsistent text.');
      }
      times.sort((a, b) => a - b);
      const original = { bytes: Buffer.byteLength(expected), median_ms: times[runs / 2], p95_ms: times[Math.floor(runs * .95)] };
      const rust = JSON.parse(execFileSync('cargo', ['run', '--locked', '--release', '-q', '-p', 'copilot-core', '--example', 'context_benchmark', '--', file, String(runs)], { cwd: path.join(root, 'rust'), encoding: 'utf8' }));
      if (rust.bytes !== original.bytes) throw new Error('Extractors returned different output lengths.');
      console.log(JSON.stringify({ document: path.basename(file), runs, original, rust }));
    }
  } finally {
    await fs.rm(folder, { recursive: true, force: true });
  }
}

main().catch(error => { console.error(error.message); process.exitCode = 1; });
