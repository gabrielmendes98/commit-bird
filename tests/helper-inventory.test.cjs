const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { inventory, writeInventory, verifyInventory } = require("../scripts/helper-inventory.cjs");

const { includeDependencyFile } = require("../scripts/stage-cursor-helper.cjs");

test("the helper excludes the node-gyp test server and retains runtime files and notices", () => {
  for (const file of ["server.key", "server.crt", "ca.crt", "ca-bundle.crt"]) {
    assert.equal(includeDependencyFile("node-gyp", path.join("test", "fixtures", file)), false);
  }
  assert.equal(includeDependencyFile("node-gyp", "test"), false);
  for (const file of ["", "package.json", "LICENSE", path.join("lib", "node-gyp.js")]) {
    assert.equal(includeDependencyFile("node-gyp", file), true);
  }
  assert.equal(includeDependencyFile("other", path.join("test", "index.js")), true);
  assert.equal(includeDependencyFile("other", path.join("node_modules", "nested")), false);
});

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "helper-inventory-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.writeFileSync(path.join(dir, "NODE-LICENSE.txt"), "Node license fixture");
  function add(location, name, license, version = "1.0.0") {
    const base = path.join(dir, "node_modules", location);
    fs.mkdirSync(base, {recursive:true});
    fs.writeFileSync(path.join(base, "package.json"), JSON.stringify({
      name, license, version, scripts:{install:"private-marker"}, _where:dir,
    }));
    return base;
  }
  const top = add("@cursor/sdk", "@cursor/sdk", "SEE LICENSE IN LICENSE.md");
  fs.writeFileSync(path.join(top, "LICENSE.md"), "SDK license fixture");
  const native = "@cursor/sdk-" + process.platform + "-" + process.arch;
  add(native, native, "MIT");
  return {dir, add, native};
}

test("runtime evidence includes scoped and nested versions without host paths", t => {
  const {dir,add} = fixture(t);
  add("dep", "dep", "MIT");
  add("@cursor/sdk/node_modules/dep", "dep", null, "2.0.0");
  writeInventory(dir);
  const report = verifyInventory(dir);
  assert.equal(report.node.version, process.versions.node);
  assert.equal(report.packages.length, 4);
  assert.deepEqual(report.packages.filter(p=>p.name==="dep").map(p=>p.version).sort(), ["1.0.0","2.0.0"]);
  assert.deepEqual(report.packages.find(p=>p.name==="@cursor/sdk").notices, ["LICENSE.md"]);
  assert.deepEqual(report.review, ["node_modules/@cursor/sdk/node_modules/dep"]);
  assert(!JSON.stringify(report).includes("private-marker"));
  assert(!JSON.stringify(report).includes(path.basename(dir)));
  add("dep", "dep", "MIT", "1.0.1");
  assert.throws(()=>verifyInventory(dir), /differs/);
});

test("helper checks reject a missing runtime license or mismatched native package", t => {
  const {dir,add,native} = fixture(t);
  fs.unlinkSync(path.join(dir, "node_modules/@cursor/sdk/LICENSE.md"));
  assert.deepEqual(inventory(dir).review, ["node_modules/@cursor/sdk"]);
  add(native, "@cursor/sdk-other", "MIT");
  assert.throws(()=>inventory(dir), /native helper/);
  fs.writeFileSync(path.join(dir, "NODE-LICENSE.txt"), "");
  assert.throws(()=>inventory(dir), /Missing Node runtime license/);
});
