// Headless contract check. Every request stays on loopback in a disposable context.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const http = require("node:http");

async function main() {
  const api = process.env.BIRD_ORIGIN;
  assert.match(api, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({
    channel: "chrome",
    headless: true,
    args: ["--disable-gpu", "--disable-background-networking"],
  });
  console.log("Chrome", browser.version());
  const callbacks = [];
  const loop = http.createServer((req, res) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (url.pathname === "/callback") callbacks.push(url);
    res.end("Return to Commit Bird");
  });
  try {
    await new Promise((resolve, reject) => {
      loop.on("error", reject);
      loop.listen(0, "127.0.0.1", resolve);
    });
    const port = loop.address().port;
    const page = await browser.newPage({
      viewport: { width: 375, height: 750 },
    });
    page.setDefaultTimeout(8000);
    const requests = [];
    await page.route("**/*", (route) => {
      const req = route.request();
      const url = new URL(req.url());
      if (![api, "http://127.0.0.1:" + port].includes(url.origin))
        return route.abort();
      if (url.pathname === "/v1/identity") requests.push(req.postDataJSON());
      return route.continue();
    });
    await page.goto(api + "/billing?session_id=ignored");
    const heading = page.getByRole("heading", { level: 1 });
    assert.equal(await heading.innerText(), "You can return to Commit Bird");
    assert.equal(
      await page.evaluate(
        () =>
          getComputedStyle(document.querySelector("main")).borderRadius ===
            "20px" &&
          document.documentElement.scrollWidth <= innerWidth &&
          !document.querySelector("button, form, script"),
      ),
      true,
    );
    const links = page.getByRole("link");
    assert.equal(await links.count(), 1);
    assert.equal(await links.getAttribute("href"), "/account");
    await page.goto(api + "/authorize");
    assert.equal(await page.locator("form").isVisible(), false);
    const email = page.locator("[name=email]");
    const pass = page.locator("[name=password]");
    const code = page.locator("[name=otp]");
    const go = page.locator("#go");
    const resend = page.getByRole("button", { name: "Send a new code" });
    const address = "new@browser.test";
    const password = "password-marker";
    const updated = "updated-marker";
    async function start(account = address) {
      const state = crypto.randomBytes(32).toString("base64url");
      const verifier = crypto.randomBytes(32).toString("base64url");
      const challenge = crypto
        .createHash("sha256")
        .update(verifier)
        .digest("base64url");
      const params = new URLSearchParams({ state, challenge, port });
      await page.goto(api + "/authorize?" + params);
      await email.fill(account);
      return async () => {
        await page
          .getByText("Return to Commit Bird", { exact: true })
          .waitFor();
        assert.equal(callbacks.length, 1);
        const callback = callbacks.shift();
        assert.deepEqual([...callback.searchParams.keys()].sort(), [
          "code",
          "state",
        ]);
        assert.equal(callback.searchParams.get("state"), state);
        const response = await fetch(api + "/v1/exchange", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            code: callback.searchParams.get("code"),
            verifier,
          }),
        });
        assert.equal(response.status, 200);
        return response.json();
      };
    }
    async function retry(expected) {
      await resend.click();
      await page.getByText("Check your email for the new code.").waitFor();
      const body = requests.at(-1);
      assert.equal(body.action, expected);
      assert.equal(body.email, address);
      assert.deepEqual(Object.keys(body).sort(), [
        "action",
        "challenge",
        "email",
      ]);
      assert.equal(await code.inputValue(), "");
      assert.equal(await email.isEditable(), false);
    }

    const signup = await start();
    await page.getByRole("button", { name: "Create account" }).click();
    await pass.fill(password);
    await go.click();
    await code.fill("000000");
    assert.equal(await email.isEditable(), false);
    await go.click();
    await page.getByText("Check your details or request a new code.").waitFor();
    assert.equal(callbacks.length, 0);
    await retry("resend");
    await code.fill("123456");
    await go.click();
    const initial = await signup();
    assert.ok(!("password" in requests.at(-1)));
    console.log(
      "PASS signup, wrong code, resend, verification and loopback exchange",
    );

    const reset = await start();
    await pass.fill(password);
    await page.getByRole("button", { name: "Forgot password?" }).click();
    await go.click();
    await code.fill("000000");
    await pass.fill("unsent-marker");
    await retry("recover");
    await pass.fill(updated);
    await code.fill("123456");
    await go.click();
    const restored = await reset();
    assert.equal(restored.id, initial.id);
    const session = (token) =>
      fetch(api + "/v1/session", {
        headers: { Authorization: "Bearer " + token },
      });
    assert.equal((await session(initial.token)).status, 401);
    assert.equal((await session(restored.token)).status, 200);
    console.log(
      "PASS password recovery, resend privacy and old session revocation",
    );

    await page.setViewportSize({ width: 1280, height: 780 });
    const login = await start();
    await pass.fill(password);
    await go.click();
    await page.getByText("Check your details or request a new code.").waitFor();
    assert.equal(callbacks.length, 0);
    await pass.fill(updated);
    await go.click();
    assert.equal((await login()).id, initial.id);
    console.log("PASS old password rejected and new password accepted");

    await start("lost-reset@browser.test");
    await page.getByRole("button", { name: "Forgot password?" }).click();
    await go.click();
    await code.fill("123456");
    await pass.fill(updated);
    await go.click();
    await page.getByText(/couldn't confirm the password change/).waitFor();
    assert.equal(callbacks.length, 0);
    assert.equal(await pass.inputValue(), "");
    assert.equal(await code.inputValue(), "");
    assert.equal(await code.isVisible(), false);
    assert.equal(await email.isEditable(), true);
    assert.equal(await go.textContent(), "Sign in");
    assert.equal(await go.isEnabled(), true);
    console.log("PASS uncertain password change clears secrets and offers sign-in");
  } finally {
    await browser.close();
    loop.close();
  }
}
main().catch((err) => {
  console.error(err.message);
  process.exitCode = 1;
});
