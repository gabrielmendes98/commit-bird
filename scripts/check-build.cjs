// Run after a build, without modifying the checkout or reading generated files.
const { execFileSync } = require("node:child_process");
const { release } = require("node:os");
const { resolve } = require("node:path");

const root = resolve(__dirname, "..");
const targets = ["api", "website", "desktop", "mac-package", "windows-package", "windows-install"];

function run(cwd, program, ...args) {
  return execFileSync(program, args, {
    cwd, encoding: "utf8", windowsHide: true, timeout: 15000,
    stdio: ["ignore", "pipe", "pipe"],
  });
}

function changes(cwd) {
  const entries = run(cwd, "git", "status", "--porcelain=v1", "--no-renames", "-z", "--untracked-files=no");
  return entries.split("\0").filter(Boolean);
}

function version(output) {
  // Keep paths, compiler flags and machine-specific configuration out of reports.
  const match = output.match(/\b[0-9]+(?:\.[0-9]+)+(?:\.windows\.[0-9]+)?\b/);
  if (!match) throw new Error("Missing tool version");
  return match[0];
}

function report(target) {
  if (!targets.includes(target)) throw new Error("Invalid build target");
  const revision = run(root, "git", "rev-parse", "HEAD").trim();
  const windows = process.platform === "win32";
  const mac = process.platform === "darwin";
  const tool = (program, ...args) => version(run(root, program, ...args));
  const tools = { node: process.versions.node, git: tool("git", "--version") };
  if (target !== "windows-install") {
    tools.npm = windows
      ? tool("cmd.exe", "/d", "/c", "npm.cmd --version")
      : tool("npm", "--version");
  }
  if (!["website", "windows-install"].includes(target)) {
    tools.rustc = tool("rustc", "--version");
    tools.cargo = tool("cargo", "--version");
  }
  if (["desktop", "api", "mac-package"].includes(target)) {
    tools.python = tool(windows ? "python" : "python3", "--version");
  }
  if (mac && ["desktop", "mac-package"].includes(target)) {
    tools.swift = tool("swiftc", "--version");
    tools.xcode = tool("xcodebuild", "-version");
  }
  if (target === "windows-install") {
    tools.powershell = tool("pwsh", "-NoProfile", "-NonInteractive", "-Command",
      "$PSVersionTable.PSVersion.ToString()");
  }
  const files = changes(root);
  return {
    target, revision, platform: process.platform, architecture: process.arch,
    os: mac ? tool("sw_vers", "-productVersion") : release(),
    tools, trackedChanges: files.length, firstChanges: files.slice(0, 20),
  };
}

if (require.main === module) {
  try {
    const result = report(process.argv[2]);
    console.log(JSON.stringify(result));
    if (result.trackedChanges) {
      console.error("Build changed tracked files. Inspect the reported Git status entries.");
      process.exitCode = 1;
    }
    if (process.env.GITHUB_ACTIONS === "true" && result.revision !== process.env.GITHUB_SHA) {
      console.error("The checkout revision differs from the workflow revision.");
      process.exitCode = 1;
    }
  } catch {
    console.error("Unable to verify the build. Check the target, Git checkout and required tools.");
    process.exitCode = 1;
  }
}

module.exports = { changes, version, report };
