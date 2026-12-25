/*
 * The build half of the prerender: renders the server bundle's page into
 * dist/index.html, then checks that every string is in the
 * catalog and that the page ships (almost) no JavaScript.
 * Runs after `vite build` and `vite build --ssr`; see the `build` script.
 */
import { readFile, readdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";
import { checkAssets } from "./check-assets.mjs";

// README.md › How it is built. React alone is several times this, so the budget
// is also what keeps it out of the page.
const JS_BUDGET_BYTES = 15 * 1024;

const dist = path.resolve(import.meta.dirname, "../dist");
const serverDir = path.join(dist, ".ssr");
const indexPath = path.join(dist, "index.html");

const { render } = await import(pathToFileURL(path.join(serverDir, "entry-server.js")).href);
const page = render();

let html = await readFile(indexPath, "utf8");
for (const [marker, markup] of [
    ["<!--site-head-->", page.head],
    ["<!--site-html-->", page.html],
]) {
    if (!html.includes(marker)) {
        throw new Error(`dist/index.html has no ${marker} marker to render into.`);
    }
    // A function, because the markup may contain `$` sequences that a string
    // replacement would expand.
    html = html.replace(marker, () => markup);
}
// A string the catalog does not have renders as its own key (src/lib/i18n.ts).
const missing = [...new Set(html.match(/site(?:\.[a-zA-Z0-9]+){2,}/g) ?? [])];
if (missing.length > 0) {
    throw new Error(`The catalog has no text for: ${missing.join(", ")}`);
}
await checkAssets(html, dist);
await writeFile(indexPath, html);
await rm(serverDir, { recursive: true });

const scripts = (await readdir(dist, { recursive: true })).filter((file) => file.endsWith(".js"));
let shipped = 0;
for (const file of scripts) {
    shipped += gzipSync(await readFile(path.join(dist, file))).length;
}
// Inline scripts count too: the budget is what the page runs, not its files.
for (const [, inline] of html.matchAll(/<script(?![^>]*\ssrc=)[^>]*>([\s\S]*?)<\/script>/g)) {
    shipped += gzipSync(inline).length;
}
if (shipped > JS_BUDGET_BYTES) {
    throw new Error(
        `The page ships ${shipped} bytes of gzipped JavaScript; the budget is ${JS_BUDGET_BYTES}. ` +
            `Files: ${scripts.join(", ")}`,
    );
}
console.log(
    `prerendered dist/index.html (${html.length} bytes); JavaScript shipped: ${shipped} of ${JS_BUDGET_BYTES} bytes gzipped`,
);
