// Check local paths and section links as GitHub sees them, including on Windows.
const test = require("node:test");
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { readFileSync } = require("node:fs");
const { posix, resolve } = require("node:path");

const root = resolve(__dirname, "..");

test("the website reproduces the desktop build commands and app facts", () => {
  // The site fact checker only reads tracked sources and uses Node built-ins.
  execFileSync(process.execPath, ["site/scripts/check-facts.mjs"], { cwd: root, encoding: "utf8" });
});

function prose(source) {
  return source.replace(/^\x60{3}[^\n]*\n[\s\S]*?^\x60{3}\s*$/gm, "")
    .replace(/\x60[^\x60\n]*\x60/g, "");
}

function anchors(source) {
  const ids = new Set();
  for (const match of source.matchAll(/^#{1,6}\s+(.+)$/gm)) {
    const name = match[1].trim().toLowerCase().replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/\s/g, "-");
    let id = name;
    for (let duplicate = 1; ids.has(id); duplicate++) id = name + "-" + duplicate;
    ids.add(id);
  }
  return ids;
}

test("guide links resolve to tracked paths, images and Markdown headings", () => {
  const tracked = new Set(execFileSync("git", ["ls-files", "-z"], { cwd: root, encoding: "utf8" })
    .split("\0").filter(Boolean));
  const dirs = new Set(["."]);
  for (const file of tracked) {
    let dir = posix.dirname(file);
    while (!dirs.has(dir)) {
      dirs.add(dir);
      dir = posix.dirname(dir);
    }
  }
  const guides = [...tracked].filter(file =>
    /^(README\.md|TODO\.md|(?:docs|rust|site|service|brand)\/.*\.md)$/.test(file));
  const sections = new Map();
  const problems = [];
  function read(file) {
    return readFileSync(resolve(root, file), "utf8");
  }
  for (const file of guides) {
    const source = prose(read(file));
    for (const match of source.matchAll(/\]\(([^)\s]+)\)/g)) {
      const href = match[1];
      if (/^(?:[a-z]+:|\/\/)/i.test(href)) continue;
      const [local, fragment] = href.split("#");
      const target = local ? posix.normalize(posix.join(posix.dirname(file), decodeURIComponent(local)))
        .replace(/\/$/, "") : file;
      if (!tracked.has(target) && !dirs.has(target)) {
        problems.push(file + " → " + href);
      } else if (fragment && target.endsWith(".md")) {
        if (!sections.has(target)) sections.set(target, anchors(read(target)));
        if (!sections.get(target).has(decodeURIComponent(fragment))) problems.push(file + " → " + href);
      }
    }
  }
  assert.ok(guides.includes("README.md") && guides.includes("docs/specs/README.md"));
  assert.deepEqual(problems, []);
});
