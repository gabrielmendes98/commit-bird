// Compute the inventory from the staged or installed tree, never the developer's workspace.
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const filename = "runtime-inventory.json";

function inventory(folder) {
  const packages = [];
  const licenseFile = "NODE-LICENSE.txt";
  assert(fs.statSync(path.join(folder, licenseFile)).size > 0, "Missing Node runtime license");

  function visit(location) {
    const dir = path.join(folder, location);
    const info = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
    assert(typeof info.name === "string" && info.name && typeof info.version === "string" && info.version,
      "Incomplete package identity");
    const notices = fs.readdirSync(dir, { withFileTypes: true })
      .filter(entry => entry.isFile() && /^(licen[cs]e|notice|copying)([.-].*)?$/i.test(entry.name))
      .map(entry => entry.name).sort();
    const license = typeof info.license === "string" ? info.license : null;
    packages.push({ name: info.name, version: info.version, location, license, notices });
    if (fs.existsSync(path.join(dir, "node_modules"))) scan(location + "/node_modules");
  }

  function scan(location) {
    for (const entry of fs.readdirSync(path.join(folder, location), { withFileTypes: true })) {
      if (entry.name.startsWith(".")) continue;
      assert(!entry.isSymbolicLink(), "Helper packages must be self-contained");
      if (!entry.isDirectory()) continue;
      const next = location + "/" + entry.name;
      if (entry.name.startsWith("@")) scan(next);
      else visit(next);
    }
  }

  scan("node_modules");
  packages.sort((a, b) => a.location < b.location ? -1 : a.location > b.location ? 1 : 0);
  const sdk = packages.find(p => p.location === "node_modules/@cursor/sdk");
  const nativeName = "@cursor/sdk-" + process.platform + "-" + process.arch;
  const native = packages.find(p => p.location === "node_modules/" + nativeName);
  assert.equal(sdk?.name, "@cursor/sdk", "Missing Cursor SDK");
  assert.equal(native?.name, nativeName, "Missing native helper for this platform");
  return {
    schema: 1, platform: process.platform, architecture: process.arch,
    node: { version: process.versions.node, licenseFile },
    packages,
    review: packages.filter(p => !p.license || (!p.notices.length && /^SEE LICEN[CS]E/i.test(p.license)))
      .map(p => p.location),
  };
}

function writeInventory(folder) {
  const report = inventory(folder);
  fs.writeFileSync(path.join(folder, filename), JSON.stringify(report, null, 2) + "\n");
}

function verifyInventory(folder) {
  const expected = JSON.parse(fs.readFileSync(path.join(folder, filename), "utf8"));
  const installed = inventory(folder);
  assert.deepEqual(installed, expected, "Installed helper differs from its runtime inventory");
  return installed;
}

if (require.main === module) {
  const report = verifyInventory(process.argv[2]);
  console.log("Verified Node", report.node.version, report.platform, report.architecture,
    report.packages.length, "packages,", report.review.length, "license entries to review");
}
module.exports = { inventory, writeInventory, verifyInventory };
