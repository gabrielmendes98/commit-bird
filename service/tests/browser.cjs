// Optional headless contract check. Uses a local API and a disposable browser context.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const http = require("node:http");
(async () => {
  const api = process.env.BIRD_ORIGIN;
  assert.match(api, /^http:\/\/127\.0\.0\.1:\d+$/);
  const nonce = crypto.randomBytes(32).toString("base64url");
  const verifier = crypto.randomBytes(32).toString("base64url");
  const challenge = crypto
    .createHash("sha256")
    .update(verifier)
    .digest("base64url");
  let callback;
  const loop = http.createServer((req, res) => {
    callback = new URL(req.url, "http://127.0.0.1");
    res.end("Return to Commit Bird");
  });
  await new Promise((resolve) => loop.listen(0, "127.0.0.1", resolve));
  const browser = await chromium.launch({
    channel: "chrome",
    headless: true,
    args: ["--disable-gpu", "--disable-background-networking"],
  });
  try {
    const page = await browser.newPage({
      viewport: { width: 375, height: 750 },
    });
    await page.route("**/*", (r) =>
      new URL(r.request().url()).hostname === "127.0.0.1"
        ? r.continue()
        : r.abort(),
    );
    await page.goto(api + "/authorize");
    assert.equal(await page.locator("form").isVisible(), false);
    await page.goto(
      api +
        "/authorize?" +
        new URLSearchParams({
          state: nonce,
          challenge,
          port: loop.address().port,
        }),
    );
    await page.getByText("Create account", { exact: true }).click();
    await page.locator("[name=email]").fill("new@browser.test");
    await page.locator("[name=password]").fill("password-marker");
    await page.locator("#go").click();
    await page.locator("[name=otp]").fill("123456");
    await page.locator("#go").click();
    await page.getByText("Return to Commit Bird", { exact: true }).waitFor();
    assert.equal(callback.pathname, "/callback");
    assert.equal(callback.searchParams.get("state"), nonce);
    assert(!callback.searchParams.has("token"));
    const response = await fetch(api + "/v1/exchange", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        code: callback.searchParams.get("code"),
        verifier,
      }),
    });
    assert.equal(response.status, 200);
    console.log(
      "PASS browser signup, verification, loopback callback and code exchange",
    );
  } finally {
    await browser.close();
    loop.close();
  }
})().catch((err) => {
  console.error(err.message);
  process.exit(1);
});
