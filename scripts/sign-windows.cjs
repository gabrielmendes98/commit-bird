// Invoked for the desktop binary, the NSIS uninstaller and the finished setup.
// Only a certificate reference crosses the process boundary. Keys stay in Windows.
const { execFileSync } = require("node:child_process");
const { existsSync, readdirSync } = require("node:fs");
const path = require("node:path");

function signingIdentity(env = process.env) {
  const thumbprint = (env.COMMIT_BIRD_CERT_SHA1 || env.MEETING_COPILOT_CERT_SHA1)?.trim().toUpperCase();
  const store = env.COMMIT_BIRD_CERT_STORE || env.MEETING_COPILOT_CERT_STORE || "CurrentUser";
  if (!/^[A-F0-9]{40}$/.test(thumbprint || "")) {
    throw new Error(
      "Set COMMIT_BIRD_CERT_SHA1 to your Windows code-signing certificate thumbprint.",
    );
  }
  if (!["CurrentUser", "LocalMachine"].includes(store)) {
    throw new Error("COMMIT_BIRD_CERT_STORE must be CurrentUser or LocalMachine.");
  }
  return { thumbprint, store };
}

function signTool() {
  const bin = path.join(process.env["ProgramFiles(x86)"], "Windows Kits", "10", "bin");
  const tool = readdirSync(bin)
    .filter((name) => /^10\.0\.\d+\.\d+$/.test(name))
    .sort((a, b) => b.localeCompare(a, "en", { numeric: true }))
    .map((name) => path.join(bin, name, "x64", "signtool.exe"))
    .find((file) => existsSync(file));
  if (!tool) throw new Error("Install the Windows SDK signing tools.");
  return tool;
}

function checkSigning() {
  const { thumbprint, store } = signingIdentity();
  signTool();
  execFileSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      `
    $ErrorActionPreference = 'Stop'
    $cert = Get-Item -LiteralPath 'Cert:\\${store}\\My\\${thumbprint}' -ErrorAction SilentlyContinue
    if (!$cert -or !$cert.HasPrivateKey -or $cert.Subject -eq $cert.Issuer -or
        '1.3.6.1.5.5.7.3.3' -notin $cert.EnhancedKeyUsageList.ObjectId -or !$cert.Verify()) {
      throw 'A trusted code-signing certificate with a private key is required.'
    }
    Write-Host "Windows publisher: $($cert.Subject)"
  `,
    ],
    { stdio: "inherit" },
  );
}

function sign(file) {
  const { thumbprint, store } = signingIdentity();
  const tool = signTool();
  // /sha1 selects a certificate by thumbprint. Both digests use SHA-256.
  execFileSync(
    tool,
    [
      "sign",
      "/s",
      "My",
      ...(store === "LocalMachine" ? ["/sm"] : []),
      "/sha1",
      thumbprint,
      "/fd",
      "SHA256",
      "/tr",
      "http://timestamp.digicert.com",
      "/td",
      "SHA256",
      file,
    ],
    { stdio: "inherit" },
  );
  execFileSync(tool, ["verify", "/pa", "/all", "/tw", file], { stdio: "inherit" });
}

if (require.main === module) {
  // NSIS supplies the temporary uninstaller path through !uninstfinalize.
  sign(process.argv[2]);
}

module.exports = { checkSigning, sign };
