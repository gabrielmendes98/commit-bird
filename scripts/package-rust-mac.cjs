// Build a standalone Rust/GPUI macOS app.
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const { seedPreview, scanPreview } = require('./check-desktop-preview.cjs');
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
    ? 'The requested signing certificate is unavailable. Install it with its private key, or choose another certificate with COMMIT_BIRD_SIGNING_IDENTITY.'
    : 'No stable signing certificate is installed. In Xcode Settings → Accounts → Manage Certificates, create an Apple Development certificate, then retry. Temporary signing changes the app identity on updates and can leave Screen Recording enabled but unusable. To explicitly accept that limitation, use npm run package:rust:mac:local.');
  if (matches.length > 1) throw new Error('Multiple signing certificates are available. Set COMMIT_BIRD_SIGNING_IDENTITY to the exact certificate name or SHA-1 hash so updates keep the same identity.');
  const selected = matches[0];
  return { identity: selected.hash, type: selected.name.startsWith('Developer ID Application:') ? 'distribution' : 'development', temporary: false };
}

function appPlist(version) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('Expected a numeric application version.');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.gabrielocc.commit-bird</string>
  <key>CFBundleName</key><string>Commit Bird</string>
  <key>CFBundleDisplayName</key><string>Commit Bird</string>
  <key>CFBundleExecutable</key><string>commit-bird</string>
  <key>CFBundleIconFile</key><string>AppIcon.icns</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Commit Bird transcribes your microphone when you select it as an audio source.</string>
  <key>NSAudioCaptureUsageDescription</key><string>Commit Bird captures system audio to transcribe meetings.</string>
  <key>NSScreenCaptureUsageDescription</key><string>Commit Bird captures system audio and screenshots you request.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Commit Bird uses macOS speech recognition when you select on-device transcription.</string>
</dict></plist>`;
}

// Bundle the checked-in PNGs directly. Both the app and Speech helper use the
// same artwork, including the small drawing at 16 pt on Retina displays.
function prepareIcon(resources) {
  const images = [
    ['icp4', '16'], ['icp5', '32'], ['ic07', '128'], ['ic08', '256'], ['ic09', '512'],
    ['ic11', '16@2x'], ['ic12', '64'], ['ic13', '256'], ['ic14', '512'], ['ic10', '1024'],
  ];
  const chunks = images.map(([type, size]) => {
    const png = fs.readFileSync(path.join(root, 'brand/commit-bird/icons', `commit-bird-${size}.png`));
    const header = Buffer.alloc(8);
    header.write(type);
    header.writeUInt32BE(8 + png.length, 4);
    return Buffer.concat([header, png]);
  });
  const header = Buffer.alloc(8);
  header.write('icns');
  header.writeUInt32BE(8 + chunks.reduce((total, chunk) => total + chunk.length, 0), 4);
  fs.writeFileSync(path.join(resources, 'AppIcon.icns'), Buffer.concat([header, ...chunks]));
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

function previewOptions(args) {
  const temporary = args.includes('--temporary-signing');
  const verify = args.includes('--verify-preview');
  if ((verify && !temporary) || args.some(arg => !['--temporary-signing', '--with-rooms', '--verify-preview'].includes(arg))) {
    throw new Error('Usage: node scripts/package-rust-mac.cjs [--temporary-signing [--verify-preview]] [--with-rooms]');
  }
  return { temporary, verify };
}

function main() {
  if (process.platform !== 'darwin') throw new Error('Build the macOS app on macOS.');
  const args = process.argv.slice(2);
  const { temporary, verify } = previewOptions(args);
  const marker = verify ? seedPreview(process.env) : null;
  const identities = temporary ? '' : execFileSync('/usr/bin/security', ['find-identity', '-v', '-p', 'codesigning'], { encoding: 'utf8' });
  const plan = signingPlan(identities, process.env.COMMIT_BIRD_SIGNING_IDENTITY?.trim() || process.env.CSC_NAME?.trim(), temporary);
  const env = { ...process.env, MACOSX_DEPLOYMENT_TARGET: '13.0', COMMIT_BIRD_HELPER_SIGNING_IDENTITY: plan.identity };
  const options = { cwd: rust, env, stdio: 'inherit' };
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: rust, env, encoding: 'utf8' }));
  const { version } = metadata.packages.find(pkg => pkg.name === 'commit-bird');
  const plist = appPlist(version);
  execFileSync('cargo', ['build', '--locked', '--release', '-p', 'commit-bird', '--bin', 'commit-bird',
    ...(args.includes('--with-rooms') ? ['--features', 'voice-rooms'] : [])], options);
  let roomProgram;
  if (args.includes('--with-rooms')) {
    const roomDir = path.join(rust, 'room-helper');
    const roomMetadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: roomDir, env, encoding: 'utf8' }));
    execFileSync('cargo', ['build', '--locked', '--release', '--bin', 'commit-bird-room'], { ...options, cwd: roomDir });
    roomProgram = path.join(roomMetadata.target_directory, 'release', 'commit-bird-room');
  }

  const release = path.join(metadata.target_directory, 'release');
  if (!fs.existsSync(path.join(release, 'commit-bird'))) throw new Error('Release binary not found. Build for the host architecture.');
  const outputDir = path.join(release, 'mac');
  fs.mkdirSync(outputDir, { recursive: true });
  const scratch = fs.mkdtempSync(path.join(outputDir, 'commit-bird-staging-'));
  const staged = path.join(scratch, 'CommitBird.app');
  const contents = path.join(staged, 'Contents');
  const macos = path.join(contents, 'MacOS');
  const resources = path.join(contents, 'Resources');
  const helpers = path.join(contents, 'Helpers');
  try {
    for (const directory of [macos, resources, helpers]) fs.mkdirSync(directory, { recursive: true });
    fs.copyFileSync(path.join(release, 'commit-bird'), path.join(macos, 'commit-bird'));
    if (roomProgram) {
      const room = path.join(macos, 'commit-bird-room');
      fs.copyFileSync(roomProgram, room);
      execFileSync('/usr/bin/codesign', ['--force', '--sign', plan.identity, room], { stdio: 'inherit' });
    }
    fs.writeFileSync(path.join(contents, 'Info.plist'), plist);
    prepareIcon(resources);
    execFileSync('/bin/bash', [path.join(root, 'scripts/build-rust-mac-helpers.sh'), macos, helpers], options);
    const cursor = path.join(resources, 'cursor-helper');
    stageCursorHelper(cursor);
    signCursorHelper(cursor, plan.identity);
    execFileSync('/usr/bin/plutil', ['-lint', path.join(contents, 'Info.plist')], { stdio: 'inherit' });
    execFileSync('/usr/bin/codesign', ['--force', '--sign', plan.identity, staged], { stdio: 'inherit' });
    execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', staged], { stdio: 'inherit' });
    if (marker) console.log('Verified Mac preview', scanPreview([staged], marker), 'files');
    const output = path.join(outputDir, 'CommitBird.app');
    publish(staged, output, `${scratch}.previous.app`);
    console.log(temporary ? 'Ad-hoc signed local preview' : 'Signed macOS app', output);
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

module.exports = { previewOptions, appPlist, signingPlan, prepareIcon };
if (require.main === module) {
  try { main(); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
