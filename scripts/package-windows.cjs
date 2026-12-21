// Run on Windows from a checkout with the root npm dependencies installed.
// An optional checkout path lets the site preview the matching rust-app build.
const { execFileSync } = require("node:child_process");
const { existsSync } = require("node:fs");
const path = require("node:path");
const { getMakeNsisPath } = require("app-builder-lib/out/toolsets/windows.js");

async function main() {
  const checkout = path.resolve(process.argv[2] || path.join(__dirname, ".."));
  const cwd = path.join(checkout, "rust");
  const icon = path.join(checkout, "brand/kite/icons/dark/kite.ico");
  if (process.platform !== "win32" || !existsSync(icon)) {
    throw new Error("Use Windows and a rust-app checkout with the Kite icon.");
  }
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--locked", "--no-deps", "--format-version", "1"],
      {
        cwd,
        encoding: "utf8",
      },
    ),
  );
  const { version } = metadata.packages.find(
    (pkg) => pkg.name === "meeting-copilot",
  );
  if (!/^\d+\.\d+\.\d+$/.test(version))
    throw new Error("Expected a numeric Windows version.");
  execFileSync(
    "cargo",
    [
      "build",
      "--locked",
      "--release",
      "-p",
      "meeting-copilot",
      "--bin",
      "meeting-copilot",
    ],
    {
      cwd,
      stdio: "inherit",
    },
  );
  // electron-builder resolves and verifies its pinned NSIS toolset in the user cache.
  const compiler = await getMakeNsisPath("1.2.1");
  const nsis = path.join(path.dirname(compiler.path), "windows");
  const release = path.join(metadata.target_directory, "release");
  const output = path.join(release, "MeetingCopilot-" + version + "-Setup.exe");
  execFileSync(
    path.join(nsis, "makensis.exe"),
    [
      "/V2",
      "/DVERSION=" + version,
      "/DAPP=" + path.join(release, "meeting-copilot.exe"),
      "/DICON=" + icon,
      "/DOUTPUT=" + output,
      path.join(__dirname, "meeting-copilot.nsi"),
    ],
    { stdio: "inherit", env: { ...process.env, NSISDIR: nsis } },
  );
  console.log("Unsigned Windows installer", output);
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
