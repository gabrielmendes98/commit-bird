const test = require("node:test");
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, writeFileSync, rmSync, realpathSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { dirname, join } = require("node:path");
const { changes, version, report } = require("../scripts/check-build.cjs");

test("build reports keep tool versions and reject unknown targets", () => {
  assert.equal(version("rustc 1.99.1 (local build)"), "1.99.1");
  assert.equal(version("git version 2.35.1.windows.2"), "2.35.1.windows.2");
  assert.equal(version("Apple Swift version 6.2.4 (swiftlang)"), "6.2.4");
  assert.equal(version("Xcode 26.2\nBuild version 17C52"), "26.2");
  assert.throws(() => version("private-marker"), /Missing tool version/);
  assert.throws(() => report("unrecognized"), /Invalid build target/);
});

test("build check reports staged edits and deletions without dumping file contents", (t) => {
  const parent = realpathSync(tmpdir());
  const cwd = mkdtempSync(join(parent, "commit-bird-build-test-"));
  t.after(() => {
    assert.equal(dirname(realpathSync(cwd)), parent);
    rmSync(cwd, { recursive: true });
  });
  const git = (...args) => execFileSync("git", args, { cwd, windowsHide: true });
  git("init", "-q");
  const path = join(cwd, "tracked file");
  writeFileSync(path, "private-marker");
  assert.deepEqual(changes(cwd), []);
  git("add", "--force", "--", "tracked file");
  assert.deepEqual(changes(cwd), ["A  tracked file"]);
  writeFileSync(path, "changed-marker");
  assert.deepEqual(changes(cwd), ["AM tracked file"]);
  rmSync(path);
  assert.deepEqual(changes(cwd), ["AD tracked file"]);
});
