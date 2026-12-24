const { test } = require('node:test');
const assert = require('node:assert/strict');
const { appPlist, signingPlan } = require('../scripts/package-rust-mac.cjs');
const development = 'A'.repeat(40), distribution = 'B'.repeat(40);
const output = `  1) ${development} "Apple Development: Example (TEAM123)"\n  2) ${distribution} "Developer ID Application: Example (TEAM123)"\n     2 valid identities found`;

test('normal packaging refuses temporary signing and ambiguous identities', () => {
  assert.throws(() => signingPlan('0 valid identities found'), /No stable signing certificate.*package:rust:mac:local/);
  assert.throws(() => signingPlan(output), /Multiple signing certificates/);
  assert.throws(() => signingPlan(output, 'missing certificate'), /requested signing certificate is unavailable/);
  assert.throws(() => signingPlan(`1) ${development} "Apple Distribution: Example"`), /No stable signing certificate/);
});

test('packaging selects the same explicit identity and correct signing type', () => {
  const plan = signingPlan(output, 'Apple Development: Example (TEAM123)');
  assert.deepEqual(plan, { identity: development, type: 'development', temporary: false });
  assert.deepEqual(signingPlan(output, development.toLowerCase()), plan);
  assert.equal(signingPlan(output, distribution).type, 'distribution');
  assert.equal(signingPlan(output.split('\n')[0]).identity, development);
});

test('temporary signing is an explicit separate packaging choice', () => {
  const plan = signingPlan('', undefined, true);
  assert.deepEqual(plan, { identity: '-', type: 'distribution', temporary: true });
  const scripts = require('../package.json').scripts;
  assert.equal(scripts['package:rust:mac'], 'node scripts/package-rust-mac.cjs');
  assert.match(scripts['package:rust:mac:local'], /--temporary-signing/);
});

test('appPlist validates numeric versions and includes required macOS usage strings', () => {
  assert.throws(() => appPlist('0.1.0-beta'), /Expected a numeric application version/);
  const plist = appPlist('0.1.0');
  assert.match(plist, /<key>CFBundleDisplayName<\/key><string>Commit Bird<\/string>/);
  assert.match(plist, /<key>CFBundleExecutable<\/key><string>commit-bird<\/string>/);
  assert.match(plist, /<key>CFBundleIdentifier<\/key><string>dev\.gabrielocc\.meeting-copilot<\/string>/);
  assert.match(plist, /<key>LSMinimumSystemVersion<\/key><string>13\.0<\/string>/);
  assert.match(plist, /<key>NSMicrophoneUsageDescription<\/key>/);
  assert.match(plist, /<key>NSAudioCaptureUsageDescription<\/key>/);
  assert.match(plist, /<key>NSScreenCaptureUsageDescription<\/key>/);
  assert.match(plist, /<key>NSSpeechRecognitionUsageDescription<\/key>/);
});
