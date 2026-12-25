const test = require("node:test");
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { readFileSync, statSync } = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "..");
const brand = "brand/commit-bird/";
const site = "site/public/";
const text = file => readFileSync(path.join(root, file), "utf8").replaceAll("\r\n", "\n");

test("the full and small logo masters are tiles and all public SVGs match their sources", () => {
  for (const file of ["commit-bird.svg", "commit-bird-small.svg", "lockup-light.svg"]) {
    const source = text(brand + file);
    assert.equal(text(site + file), source, file);
    if (file.startsWith("commit-bird")) {
      assert.match(source, /<rect [^>]*fill="#3F0248"/);
      assert.deepEqual([...source.matchAll(/fill="(#[A-F0-9]{6})"/g)].map(match => match[1]),
        ["#3F0248", "#FFAD00", "#FFF2DC"]);
    }
  }
  assert.doesNotMatch(text(brand + "bird.svg"), /<rect /);
});

test("every local brand guide link and image resolves to a tracked nonempty file", () => {
  const tracked = new Set(execFileSync("git", ["ls-files", "-z", "--", brand], { cwd: root, encoding: "utf8" }).split("\0"));
  const refs = [...text(brand + "index.html").matchAll(/\b(?:src|href)="([^"]+)"/g)];
  assert.ok(refs.length > 0);
  for (const [, file] of refs) {
    if (/^(?:#|https?:)/i.test(file)) continue;
    const name = brand + file.split(/[?#]/)[0];
    assert.ok(tracked.has(name), name);
    assert.ok(statSync(path.join(root, name)).size > 0, name);
  }
});

test("the public page checks local imagery, metadata and code with exact case", async () => {
  const { pageAssets, checkAssets } = await import("../site/scripts/check-assets.mjs");
  const page = [
    '<img loading="lazy" src="/shots/window-history.png?updated=1">',
    '<link rel="icon" href="/commit-bird-small.svg">',
    '<meta property="og:image" content="https://commitbird.com/commit-bird.png">',
    '<link href="/style.css" rel="stylesheet"><script type="module" src="/index.js"></script>',
    '<a href="/downloads/app.exe">Install</a><img src="https://example.com/remote.png">',
    '<link rel="canonical" href="https://commitbird.com/"><img src="data:image/png;base64,AAAA">',
  ].join("");
  assert.deepEqual([...pageAssets(page)], [
    "shots/window-history.png", "commit-bird-small.svg", "commit-bird.png", "style.css", "index.js",
  ]);
  const folder = path.join(root, site);
  await checkAssets('<img src="/commit-bird.svg">', folder);
  for (const name of ["COMMIT-BIRD.svg", "missing.svg", "shots", ".ssr/entry-server.js"]) {
    await assert.rejects(checkAssets('<img src="/' + name + '">', folder), /site asset/);
  }
});
