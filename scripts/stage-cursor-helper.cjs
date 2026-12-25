// Package only the Cursor SDK dependency tree and its on-demand Node runtime.
// Both come from the same host architecture used to build the Rust executable.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const modules = path.join(root, 'node_modules');

function findPackage(name, from) {
  for (let directory = from; directory.startsWith(root + path.sep) || directory === root; directory = path.dirname(directory)) {
    const candidate = path.join(directory, 'node_modules', name);
    if (fs.existsSync(path.join(candidate, 'package.json'))) return candidate;
    if (directory === root) break;
  }
  return null;
}

function includeDependencyFile(name, relative) {
  const parts = relative.split(path.sep);
  // node-gyp ships a sample TLS key and certificates for its own test server.
  // Keep the runtime and license intact and leave the test suite out of both bundles.
  if (name === 'node-gyp' && parts[0] === 'test') return false;
  return !parts.includes('node_modules');
}

function stageCursorHelper(destination) {
  const copied = new Set();
  const targetModules = path.join(destination, 'node_modules');

  function copyPackage(name, from, required = true) {
    const source = findPackage(name, from);
    if (!source) {
      if (required) throw new Error(`Missing Cursor helper dependency ${name}. Run npm ci first.`);
      return;
    }
    if (copied.has(source)) return;
    copied.add(source);
    const relative = path.relative(modules, source);
    if (relative.startsWith('..') || path.isAbsolute(relative)) throw new Error('Dependency is outside the locked node_modules tree.');
    const manifest = JSON.parse(fs.readFileSync(path.join(source, 'package.json'), 'utf8'));
    fs.cpSync(source, path.join(targetModules, relative), {
      recursive: true,
      filter: file => includeDependencyFile(manifest.name, path.relative(source, file)),
    });
    for (const dependency of Object.keys(manifest.dependencies || {})) {
      copyPackage(dependency, source, !Object.hasOwn(manifest.optionalDependencies || {}, dependency));
    }
    for (const dependency of Object.keys(manifest.optionalDependencies || {})) copyPackage(dependency, source, false);
    for (const dependency of Object.keys(manifest.peerDependencies || {})) copyPackage(dependency, source, false);
  }

  fs.mkdirSync(destination, { recursive: true });
  copyPackage('@cursor/sdk', root);
  copyPackage(`@cursor/sdk-${process.platform}-${process.arch}`, root);
  const node = path.join(destination, process.platform === 'win32' ? 'node.exe' : 'node');
  fs.copyFileSync(process.execPath, node);
  if (process.platform !== 'win32') fs.chmodSync(node, 0o755);
  const nodeDirectory = path.dirname(process.execPath);
  const license = [nodeDirectory, path.dirname(nodeDirectory)].flatMap(folder => ['LICENSE', 'LICENSE.txt'].map(file => path.join(folder, file))).find(file => fs.existsSync(file));
  if (!license) throw new Error('The Node runtime license was not found. Use an official Node distribution for packaging.');
  fs.copyFileSync(license, path.join(destination, 'NODE-LICENSE.txt'));
  fs.copyFileSync(path.join(root, 'scripts/cursor-bridge.cjs'), path.join(destination, 'bridge.cjs'));
  require('./helper-inventory.cjs').writeInventory(destination);
  // Verify the packaged SDK can persist only the records handled by desktop cleanup.
  execFileSync(node, [path.join(__dirname, 'check-cursor-store.cjs'), path.resolve(destination)], {
    cwd: destination, stdio: 'inherit', windowsHide: true,
  });
}

module.exports = { stageCursorHelper, includeDependencyFile };
