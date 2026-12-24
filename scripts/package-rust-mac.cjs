// Build a standalone Rust/GPUI macOS app.
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const { stageCursorHelper } = require('./stage-cursor-helper.cjs');

const root = path.resolve(__dirname, '..');
const rust = path.join(root, 'rust');

function signingPlan(output, requested, temporary = false) {
  if (temporary) return { identity: '-', type: 'distribution', temporary: true };
  const identities = [...output.matchAll(/^\s*\d+\)\s+([A-Fa-f0-9]{40})\s+"([^"]+)"/gm)]
    .map(([, hash, name]) => ({ hash, name }))
    .filter(({ name }) => /^(Developer ID Application|Apple Development|Mac Developer):/.test(name));
  const matches = requested ? identities.filter(({ hash, name }) => hash.toLowerCase() === requested.toLowerCase() || name === requested) : identities;
  if (!matches.length) throw new Error(requested
    ? 'The requested signing certificate is unavailable. Install it with its private key, or choose another certificate with MEETING_COPILOT_SIGNING_IDENTITY.'
    : 'No stable signing certificate is installed. In Xcode Settings → Accounts → Manage Certificates, create an Apple Development certificate, then retry. Temporary signing changes the app identity on updates and can leave Screen Recording enabled but unusable. To explicitly accept that limitation, use npm run package:rust:mac:local.');
  if (matches.length > 1) throw new Error('Multiple signing certificates are available. Set MEETING_COPILOT_SIGNING_IDENTITY to the exact certificate name or SHA-1 hash so updates keep the same identity.');
  const selected = matches[0];
  return { identity: selected.hash, type: selected.name.startsWith('Developer ID Application:') ? 'distribution' : 'development', temporary: false };
}

function appPlist(version) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('Expected a numeric application version.');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.gabrielocc.meeting-copilot</string>
  <key>CFBundleName</key><string>Meeting Copilot</string>
  <key>CFBundleDisplayName</key><string>Meeting Copilot</string>
  <key>CFBundleExecutable</key><string>meeting-copilot</string>
  <key>CFBundleIconFile</key><string>AppIcon.icns</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Meeting Copilot transcribes your microphone when you select it as an audio source.</string>
  <key>NSAudioCaptureUsageDescription</key><string>Meeting Copilot captures system audio to transcribe meetings.</string>
  <key>NSScreenCaptureUsageDescription</key><string>Meeting Copilot captures system audio and screenshots you request.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Meeting Copilot uses macOS speech recognition when you select on-device transcription.</string>
</dict></plist>`;
}

function prepareIcon(resources, scratch) {
  const iconset = path.join(scratch, 'AppIcon.iconset');
  fs.mkdirSync(iconset);
  const source = path.join(root, 'brand/kite/icons/kite-1024.png');
  for (const size of [16, 32, 128, 256, 512]) {
    for (const scale of [1, 2]) {
      const pixels = String(size * scale);
      const file = `icon_${size}x${size}${scale === 2 ? '@2x' : ''}.png`;
      execFileSync('/usr/bin/sips', ['-z', pixels, pixels, source, '--out', path.join(iconset, file)], { stdio: ['ignore', 'ignore', 'inherit'] });
    }
  }
  execFileSync('/usr/bin/iconutil', ['-c', 'icns', iconset, '-o', path.join(resources, 'AppIcon.icns')], { stdio: 'inherit' });
}

function publish(staged, output, backup) {
  if (fs.existsSync(output)) fs.renameSync(output, backup);
  try {
    fs.renameSync(staged, output);
  } catch (error) {
    if (fs.existsSync(backup)) {
      try { fs.renameSync(backup, output); }
      catch { throw new Error(`Could not restore the previous bundle. It remains at ${backup}.`); }
    }
    throw error;
  }
  if (fs.existsSync(backup)) fs.rmSync(backup, { recursive: true, force: true });
}

function signCursorHelper(folder, identity) {
  for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
    const name = path.join(folder, entry.name);
    if (entry.isDirectory()) signCursorHelper(name, identity);
    if (!entry.isFile()) continue;
    if (!(fs.statSync(name).mode & 0o111) && !/\.(node|dylib)$/.test(name)) continue;
    const info = execFileSync('/usr/bin/file', ['-b', name], { encoding: 'utf8' });
    if (info.startsWith('Mach-O')) {
      execFileSync('/usr/bin/codesign', ['--force', '--sign', identity, name], { stdio: 'inherit' });
    }
  }
}

function main() {
  if (process.platform !== 'darwin') throw new Error('Build the macOS app on macOS.');
  const args = process.argv.slice(2);
  if (args.some(arg => !['--temporary-signing', '--with-rooms'].includes(arg))) throw new Error('Usage: node scripts/package-rust-mac.cjs [--temporary-signing] [--with-rooms]');
  const temporary = args.includes('--temporary-signing');
  const identities = temporary ? '' : execFileSync('/usr/bin/security', ['find-identity', '-v', '-p', 'codesigning'], { encoding: 'utf8' });
  const plan = signingPlan(identities, process.env.MEETING_COPILOT_SIGNING_IDENTITY?.trim() || process.env.CSC_NAME?.trim(), temporary);
  const env = { ...process.env, MACOSX_DEPLOYMENT_TARGET: '13.0', MEETING_COPILOT_HELPER_SIGNING_IDENTITY: plan.identity };
  const options = { cwd: rust, env, stdio: 'inherit' };
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: rust, env, encoding: 'utf8' }));
  const { version } = metadata.packages.find(pkg => pkg.name === 'meeting-copilot');
  const plist = appPlist(version);
  execFileSync('cargo', ['build', '--locked', '--release', '-p', 'meeting-copilot', '--bin', 'meeting-copilot',
    ...(args.includes('--with-rooms') ? ['--features', 'voice-rooms'] : [])], options);
  let roomProgram;
  if (args.includes('--with-rooms')) {
    const roomDir = path.join(rust, 'room-helper');
    const roomMetadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: roomDir, env, encoding: 'utf8' }));
    execFileSync('cargo', ['build', '--locked', '--release', '--bin', 'copilot-room'], { ...options, cwd: roomDir });
    roomProgram = path.join(roomMetadata.target_directory, 'release', 'copilot-room');
  }

  const release = path.join(metadata.target_directory, 'release');
  if (!fs.existsSync(path.join(release, 'meeting-copilot'))) throw new Error('Release binary not found. Build for the host architecture.');
  const outputDir = path.join(release, 'mac');
  fs.mkdirSync(outputDir, { recursive: true });
  const scratch = fs.mkdtempSync(path.join(outputDir, '.staging-'));
  const staged = path.join(scratch, 'Meeting Copilot.app');
  const contents = path.join(staged, 'Contents');
  const macos = path.join(contents, 'MacOS');
  const resources = path.join(contents, 'Resources');
  const helpers = path.join(contents, 'Helpers');
  try {
    for (const directory of [macos, resources, helpers]) fs.mkdirSync(directory, { recursive: true });
    fs.copyFileSync(path.join(release, 'meeting-copilot'), path.join(macos, 'meeting-copilot'));
    if (roomProgram) {
      const room = path.join(macos, 'copilot-room');
      fs.copyFileSync(roomProgram, room);
      execFileSync('/usr/bin/codesign', ['--force', '--sign', plan.identity, room], { stdio: 'inherit' });
    }
    fs.writeFileSync(path.join(contents, 'Info.plist'), plist);
    prepareIcon(resources, scratch);
    execFileSync('/bin/bash', [path.join(root, 'scripts/build-rust-mac-helpers.sh'), macos, helpers], options);
    const cursor = path.join(resources, 'cursor-helper');
    stageCursorHelper(cursor);
    signCursorHelper(cursor, plan.identity);
    execFileSync('/usr/bin/plutil', ['-lint', path.join(contents, 'Info.plist')], { stdio: 'inherit' });
    execFileSync('/usr/bin/codesign', ['--force', '--sign', plan.identity, staged], { stdio: 'inherit' });
    execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', staged], { stdio: 'inherit' });
    const output = path.join(outputDir, 'Meeting Copilot.app');
    publish(staged, output, `${scratch}.previous.app`);
    console.log(temporary ? 'Ad-hoc signed local preview' : 'Signed macOS app', output);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

module.exports = { appPlist, signingPlan };
if (require.main === module) {
  try { main(); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
