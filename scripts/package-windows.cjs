// Run on Windows from a checkout with the root npm dependencies installed.
// An optional checkout path lets the site preview the matching desktop build.
const { execFileSync } = require("node:child_process");
const { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, renameSync, rmSync } = require("node:fs");
const path = require("node:path");
const { getMakeNsisPath } = require("app-builder-lib/out/toolsets/windows.js");
const { checkSigning, sign } = require("./sign-windows.cjs");
const { stageCursorHelper } = require("./stage-cursor-helper.cjs");
const { seedPreview, scanPreview } = require("./check-windows-preview.cjs");

async function main() {
  const args = process.argv.slice(2);
  const signed = args.includes("--sign");
  const verify = args.includes("--verify-preview");
  const paths = args.filter((arg) => arg !== "--sign" && arg !== "--verify-preview");
  if ((signed && verify) || paths.length > 1 || paths[0]?.startsWith("-")) {
    throw new Error("Usage: node scripts/package-windows.cjs [checkout] [--sign | --verify-preview]");
  }
  const checkout = path.resolve(paths[0] || path.join(__dirname, ".."));
  const cwd = path.join(checkout, "rust");
  const icon = path.join(checkout, "brand/commit-bird/icons/commit-bird.ico");
  if (process.platform !== "win32" || !existsSync(icon)) {
    throw new Error("Use Windows and a Commit Bird checkout with the Commit Bird icon.");
  }
  if (signed) checkSigning();
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
      cwd,
      encoding: "utf8",
    }),
  );
  const { version } = metadata.packages.find((pkg) => pkg.name === "commit-bird");
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error("Expected a numeric Windows version.");
  // Resolve the toolset before replacing authentication variables with synthetic values.
  const previewCompiler = verify ? await getMakeNsisPath("1.2.1") : null;
  const marker = verify ? seedPreview(process.env) : null;
  execFileSync(
    "cargo",
    ["build", "--locked", "--release", "-p", "commit-bird", "--bin", "commit-bird"],
    {
      cwd,
      stdio: "inherit",
    },
  );
  // electron-builder resolves and verifies its pinned NSIS toolset in the user cache.
  const compiler = previewCompiler ?? await getMakeNsisPath("1.2.1");
  const nsis = path.join(path.dirname(compiler.path), "windows");
  const release = path.join(metadata.target_directory, "release");
  const folder = signed ? path.join(release, "signed") : release;
  const output = path.join(folder, "CommitBird-" + version + "-Setup.exe");
  const app = path.join(release, "commit-bird.exe");
  const staged = path.join(folder, "app-" + process.pid + ".exe");
  const setup = path.join(folder, "setup-" + process.pid + ".exe");
  mkdirSync(folder, { recursive: true });
  const cursor = mkdtempSync(path.join(folder, "commit-bird-cursor-"));
  try {
    stageCursorHelper(cursor);
    if (marker) {
      const count = scanPreview([app, icon, cursor], marker);
      console.log("Verified Windows preview inputs", count, "files");
    }
    // Never sign Cargo's cached artifact or expose a half-signed installer.
    if (signed) {
      copyFileSync(app, staged);
      sign(staged);
    }
    execFileSync(
      path.join(nsis, "makensis.exe"),
      [
        "/V2",
        "/DVERSION=" + version,
        "/DAPP=" + (signed ? staged : app),
        "/DICON=" + icon,
        "/DOUTPUT=" + setup,
        "/DCURSOR_HELPER=" + cursor,
        ...(signed
          ? [
              "/DNODE=" + process.execPath,
              "/DSIGN_SCRIPT=" + require.resolve("./sign-windows.cjs"),
            ]
          : []),
        path.join(__dirname, "commit-bird.nsi"),
      ],
      { stdio: "inherit", env: { ...process.env, NSISDIR: nsis } },
    );
    if (signed) sign(setup);
    if (marker) scanPreview([setup], marker);
    renameSync(setup, output);
    if (marker && process.env.GITHUB_OUTPUT) {
      appendFileSync(process.env.GITHUB_OUTPUT, "version=" + version + "\n");
    }
    console.log(signed ? "Signed Windows installer" : "Unsigned Windows installer", output);
  } finally {
    if (signed) rmSync(staged, { force: true });
    rmSync(setup, { force: true });
    rmSync(cursor, { force: true, recursive: true });
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
