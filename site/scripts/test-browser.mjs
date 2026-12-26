// Exercise the built public page on loopback. Never fetch external downloads.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";
import { build, preview } from "vite";

const server = await preview({
    configFile: false,
    logLevel: "silent",
    preview: { host: "127.0.0.1", port: 0, open: false },
});
const base = "http://127.0.0.1:" + server.httpServer.address().port;
// Reach actions from the current tab order. Calling focus() would also work
// on a link accidentally removed from keyboard navigation.
async function tabTo(page, target) {
    const namedLinks = page.getByRole("link", { name: /\S/ });
    assert.equal(await target.and(namedLinks).count(), 1, "Accessible link name on " + target);
    for (let step = 0; step < 24; step++) {
        await page.keyboard.press("Tab");
        const focus = await target.evaluate((element) => {
            if (element !== document.activeElement) return null;
            const box = element.getBoundingClientRect();
            const style = getComputedStyle(element);
            return {
                ring: element.matches(":focus-visible") && parseFloat(style.outlineWidth) > 0,
                visible:
                    box.left >= -1 &&
                    box.right <= innerWidth + 1 &&
                    box.top >= -1 &&
                    box.bottom <= innerHeight + 1,
            };
        });
        if (focus) {
            assert.deepEqual(focus, { ring: true, visible: true }, "Keyboard focus on " + target);
            return;
        }
    }
    assert.fail("Unreachable by Tab: " + target);
}

// The built page has no account links until the service has an address. Render
// the same page with one, for the styles and scripts already in dist/.
async function withAccount(url) {
    const outDir = await mkdtemp(path.join(tmpdir(), "commit-bird-account-"));
    try {
        await build({
            logLevel: "silent",
            build: { ssr: "src/entry-server.tsx", outDir, copyPublicDir: false },
            define: { "import.meta.env.VITE_ACCOUNT_URL": JSON.stringify(url) },
        });
        const entry = pathToFileURL(path.join(outDir, "entry-server.js"));
        const { html } = (await import(entry.href)).render();
        const page = await readFile(
            path.resolve(import.meta.dirname, "../dist/index.html"),
            "utf8",
        );
        return page.replace(/(<body>)[\s\S]*(<\/body>)/, (_, open, close) => open + html + close);
    } finally {
        await rm(outDir, { recursive: true, force: true });
    }
}

let browser;
try {
    browser = await chromium.launch({
        channel: "chrome",
        headless: true,
        args: ["--disable-gpu", "--disable-background-networking"],
    });
    console.log("Chrome", browser.version());
    for (const scenario of [
        { width: 320, js: false },
        // CSS viewport and pixel density of a 1280 x 820 window at 400% zoom.
        { width: 320, height: 205, scale: 4, js: true },
        { width: 375, js: true },
        { width: 1440, js: true },
    ]) {
        const page = await browser.newPage({
            viewport: { width: scenario.width, height: scenario.height ?? 820 },
            deviceScaleFactor: scenario.scale ?? 1,
            reducedMotion: "reduce",
            javaScriptEnabled: scenario.js,
        });
        page.setDefaultTimeout(8000);
        const errors = [];
        page.on("pageerror", (error) => errors.push(error.message));
        await page.route("**/*", (route) =>
            new URL(route.request().url()).origin === base ? route.continue() : route.abort(),
        );
        await page.goto(base);
        assert.equal(
            await page.evaluate(() => getComputedStyle(document.documentElement).scrollBehavior),
            "auto",
        );
        const missing = await page
            .locator('a[href^="#"]')
            .evaluateAll((anchors) =>
                anchors
                    .map((a) => a.hash.slice(1))
                    .filter((id) => id && !document.getElementById(id)),
            );
        assert.deepEqual(missing, []);
        const cta = page.locator(".hero-actions a").first();
        const dest = await cta.getAttribute("href");
        if (!scenario.js) assert.equal(dest, "#platforms");
        assert.ok(["#platforms", "#download", "#mac-setup"].includes(dest));
        await tabTo(page, cta);
        await page.keyboard.press("Enter");
        await page.waitForURL(base + "/" + dest);
        const check = async (selector) => {
            const active = page.locator(selector);
            await active.waitFor({ state: "visible" });
            assert.equal(await page.locator("#download .dl-page:visible").count(), 1);
            const overflow = await active.evaluate((element) => {
                const rect = element.getBoundingClientRect();
                return [...element.querySelectorAll("a,summary")]
                    .filter((a) => {
                        const bounds = a.getBoundingClientRect();
                        return (
                            bounds.width > 0 &&
                            (bounds.left < rect.left - 1 || bounds.right > rect.right + 1)
                        );
                    })
                    .map((a) => a.textContent.trim());
            });
            assert.deepEqual(
                overflow,
                [],
                "Clipped download links at " +
                    scenario.width +
                    "px in " +
                    selector +
                    " " +
                    overflow,
            );
        };
        await check(dest === "#download" ? ".dl-direct" : dest);
        await page.goto(base + "/#platforms");
        await check("#platforms");
        const mac = page.locator('#platforms a[href="#mac-setup"]');
        await tabTo(page, mac);
        await page.keyboard.press("Enter");
        await check("#mac-setup");
        await page.goBack();
        await check("#platforms");
        await page.goto(base + "/#download");
        await check(".dl-direct");
        const guide = page.locator('.dl-direct a[href="#install"]');
        await tabTo(page, guide);
        await page.keyboard.press("Enter");
        await check("#install");
        const retryLink = page.locator("#install a[download]");
        await tabTo(page, retryLink);
        const retry = await retryLink.getAttribute("href");
        assert.equal(retry, await page.locator(".dl-direct a[download]").getAttribute("href"));
        await page.goBack();
        await check(".dl-direct");
        await guide.click();
        await check("#install");
        assert.deepEqual(errors, []);
        await page.close();
        console.log(
            "PASS platform choice, keyboard, history, reduced motion and retry at " +
                scenario.width +
                "x" +
                (scenario.height ?? 820) +
                " CSS px, scripts " +
                scenario.js,
        );
    }
    const service = "https://account.example";
    const linked = await withAccount(service);
    for (const width of [320, 768, 1440]) {
        const page = await browser.newPage({ viewport: { width, height: 820 } });
        page.setDefaultTimeout(8000);
        const visits = [];
        await page.route("**/*", (route) => {
            const url = new URL(route.request().url());
            if (url.origin === service) {
                visits.push(url.pathname);
                return route.fulfill({ contentType: "text/html", body: "<h1>Account</h1>" });
            }
            if (url.origin !== base) return route.abort();
            return url.pathname === "/"
                ? route.fulfill({ contentType: "text/html", body: linked })
                : route.continue();
        });
        await page.goto(base);
        assert.equal(
            await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
            true,
            "Account links overflow at " + width + "px",
        );
        // One link beside the brand on small screens, and GitHub stays in the footer.
        assert.equal(await page.locator(".site-nav a:visible").count(), width < 1024 ? 1 : 9);
        const signIn = page.locator(".site-nav").getByRole("link", { name: "Sign in" });
        await tabTo(page, signIn);
        await page.keyboard.press("Enter");
        await page.waitForURL(service + "/account");
        await page.goBack();
        const footer = page.getByRole("navigation", { name: "Account" });
        await footer.getByRole("link", { name: "Choose a plan" }).click();
        await page.waitForURL(service + "/account#plans");
        await page.goBack();
        await footer.getByRole("link", { name: "Manage billing" }).click();
        await page.waitForURL(service + "/account");
        // Nothing is requested until the visitor follows a link.
        assert.deepEqual(visits, ["/account", "/account", "/account"]);
        await page.close();
        console.log("PASS account links by keyboard and pointer at " + width + "px");
    }
} finally {
    await browser?.close();
    await server.close();
}
