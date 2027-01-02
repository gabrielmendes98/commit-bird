// Exercise path filters for single-file PRs. These workflows use simple positive
// patterns. Reject unhandled syntax instead of silently approximating it.
const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");

const definitions = new Map(["rust-validation", "service-site", "windows-installer"].map(name =>
  [name, readFileSync(resolve(__dirname, "../.github/workflows", name + ".yml"), "utf8").replaceAll("\r", "")]));

function paths(workflow) {
  const block = workflow.match(/^  pull_request:\n    paths:\n((?:      - [^\n]*\n)+)/m);
  assert(block, "Expected an explicit pull_request paths block");
  return block[1].trimEnd().split("\n").map(line => {
    const rule = line.match(/^      - '([a-zA-Z0-9_./*-]+)'$/);
    assert(rule, "Review the new pattern before adapting the test: " + line);
    const pattern = rule[1].split("/").map((part, i, parts) => {
      if (part === "**") return i === parts.length-1 ? ".*" : "(?:[^/]+/)*";
      return part.replaceAll(".", "\\.").replaceAll("*", "[^/]*") + (i === parts.length-1 ? "" : "/");
    }).join("");
    return new RegExp("^" + pattern + "$");
  });
}

test("each shipping input triggers the relevant checks even when changed alone", () => {
  const matrix = {
    "rust-validation": [
      "rust/Cargo.lock", "rust/crates/app/src/main.rs", "rust/e2e/run_regression.py",
      "native/audio-capture/main.swift", "native/speech-transcribe/main.swift", "scripts/package-rust-mac.cjs",
      "scripts/build-rust-mac-helpers.sh", "package-lock.json", "tests/desktop-release.test.cjs",
    ],
    "service-site": [
      "site/src/lib/env.ts", "site/package-lock.json", "site/scripts/test-browser.mjs",
      "service/migrations/0001_accounts.sql", "service/src/auth.rs", "service/Cargo.lock",
      "service/tests/package-lock.json", "service/web/auth.js", "scripts/connect-mac-release.cjs",
      "rust/crates/app/src/ui/settings/agent.rs", "rust/crates/core/src/settings.rs",
      "rust/crates/platform/src/secrets.rs", "rust/README.md", "docs/specs/README.md",
      "tests/guide-links.test.cjs", "package.json", "package-lock.json",
    ],
    "windows-installer": [
      "scripts/package-windows.cjs", "scripts/test-windows-installer.ps1", "scripts/commit-bird.nsi",
      "scripts/check-cursor-store.cjs", "scripts/check-desktop-preview.cjs", "scripts/windows-profile-fixture.ps1", "tests/windows-profile-fixture.ps1",
      "scripts/sign-windows.cjs", "scripts/stage-cursor-helper.cjs", "scripts/helper-inventory.cjs", "package-lock.json",
      "rust/Cargo.toml", "rust/Cargo.lock", "rust/crates/app/Cargo.toml",
    ],
  };
  for (const [name, files] of Object.entries(matrix)) {
    const rules = paths(definitions.get(name));
    for (const file of files.concat(".github/workflows/" + name + ".yml", "scripts/check-build.cjs")) {
      assert(rules.some(rule => rule.test(file)), name + " misses " + file);
    }
  }
});

test("untrusted builds use pinned actions and do not retain the checkout credential", () => {
  for (const [name, workflow] of definitions) {
    assert.match(workflow, /^permissions:\n  contents: read\n\n?(?:jobs:|concurrency:)/m);
    assert.doesNotMatch(workflow, /pull_request_target:|secrets\.|secrets\[/);
    const uses = [...workflow.matchAll(/^\s*(?:- )?uses:\s*(\S+)/gm)];
    assert(uses.length > 0);
    for (const [line, ref] of uses) {
      assert.match(ref, /@[0-9a-f]{40}$/, name + " must pin " + line);
    }
    const checkouts = workflow.match(/uses: actions\/checkout@/g) ?? [];
    assert(checkouts.length > 0);
    for (const block of workflow.split("uses: actions/checkout@").slice(1)) {
      assert.match(block.split("\n      - ")[0], /persist-credentials: false/);
    }
  }
  assert.ok(definitions.get("rust-validation").includes("run: npm run package:rust:mac:local -- --verify-preview"));
  const installer = definitions.get("windows-installer");
  assert.match(installer, /if: github.event_name == 'pull_request' \|\| vars.COMMIT_BIRD_CERT_SHA1 == ''/);
  assert.match(installer, /COMMIT_BIRD_CERT_SHA1: .*github.event_name != 'pull_request' && vars.COMMIT_BIRD_CERT_SHA1 \|\| ''/);
});

test("only the checked unsigned installer can be uploaded from a pull request", () => {
  const installer = definitions.get("windows-installer");
  const uploads = installer.split("\n      - ").filter(step => step.includes("actions/upload-artifact@"));
  assert.equal(uploads.length, 2);
  assert.ok(installer.includes("run: ./tests/windows-profile-fixture.ps1"));
  assert.equal(installer.match(/-ExerciseReinstall/g)?.length, 1);
  assert.ok(installer.includes("-UnsignedPreview -ExerciseReinstall"));
  assert.match(installer, /- id: preview_package\n        run: node scripts\/package-windows\.cjs --verify-preview\n/);
  assert.match(uploads[0], /^uses: actions\/upload-artifact@/);
  assert.deepEqual(uploads[0].split("\n\n  test:")[0].split("\n").slice(1).map(line => line.trim()).filter(Boolean), [
    "with:", "name: unsigned-preview",
    "path: rust/target/release/CommitBird-${{ steps.preview_package.outputs.version }}-Setup.exe",
    "if-no-files-found: error", "retention-days: 1",
  ]);
  assert.match(uploads[1], /^if: env\.COMMIT_BIRD_CERT_SHA1 != ''\n/);
  for (const name of ["service-site", "rust-validation"]) {
    assert.doesNotMatch(definitions.get(name), /actions\/upload-artifact@/);
  }
});

test("the full desktop rehearsal builds the locked site in each OS checkout", () => {
  const job = definitions.get("rust-validation").split("\n  mac-package:")[0];
  assert.match(job, /matrix:[\s\S]*macos-26[\s\S]*windows-2025/);
  const steps = job.split("\n      - ").filter(step => step.includes("working-directory: site"));
  assert.deepEqual(steps.map(step => step.match(/run: (.+)/)?.[1]), ["npm ci", "npm run build"]);
  for (const step of steps) assert.match(step, /^if: inputs\.windows_desktop\n/);
  assert.ok(job.indexOf(steps[1]) < job.indexOf("node scripts/check-build.cjs desktop"));
});

test("Windows UI runs on a separate VM and checks permissions first", () => {
  const [other, ui] = definitions.get("rust-validation").split("\n  windows-ui:");
  assert.ok(other.includes("tests/native.py --browser --desktop"));
  assert.ok(!other.includes("target/regression-ci"));
  assert.ok(!ui.includes("tests/native.py"));
  assert.ok(ui.includes("inputs.windows_ui_only") && ui.includes("inputs.windows_desktop"));
  const preflight = ui.indexOf("target/permission-ci permissions");
  assert.ok(preflight > 0 && ui.indexOf("target/regression-ci") > preflight);
});

test("each CI job records tool versions and checks tracked files even after failure", () => {
  const expected = {
    "rust-validation": ["desktop", "mac-package", "desktop"],
    "service-site": ["api", "website"],
    "windows-installer": ["windows-package", "windows-install"],
  };
  for (const [name, workflow] of definitions) {
    const jobs = workflow.split("\njobs:\n")[1].split(/^  [\w-]+:\n/gm).slice(1);
    assert.equal(jobs.length, expected[name].length);
    for (const [index, job] of jobs.entries()) {
      const target = expected[name][index];
      const path = target === "api" ? "../scripts" : "scripts";
      assert.ok(job.includes('if: "!cancelled()"\n        run: node ' + path + "/check-build.cjs " + target + "\n"), target);
    }
  }
});
