// The account page as a visitor uses it. contract.py prepares the accounts and
// answers as Stripe. The payment pages themselves are blocked and replaced.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");

async function main() {
  const api = process.env.BIRD_ORIGIN;
  assert.match(api, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({
    channel: "chrome",
    headless: true,
    args: ["--disable-gpu", "--disable-background-networking"],
  });
  try {
    const page = await browser.newPage({
      viewport: { width: 320, height: 700 },
    });
    page.setDefaultTimeout(8000);
    const errors = [];
    const tokens = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.route("**/*", (route) => {
      const url = new URL(route.request().url());
      if (url.hostname.endsWith(".stripe.test"))
        return route.fulfill({
          contentType: "text/html",
          body: "<h1>Stripe</h1>",
        });
      if (url.origin !== api) return route.abort();
      const sent = route.request().headers().authorization;
      if (sent) tokens.push(sent);
      return route.continue();
    });
    const button = (name) => page.getByRole("button", { name, exact: true });
    const status = page.getByRole("status");
    const plans = page.locator("#plans button");
    async function signIn(name, address = "/account") {
      await page.goto(api + address);
      await page.locator("[name=email]").fill(name + "@fixture.test");
      await page.locator("[name=password]").fill("password-marker");
      await page.keyboard.press("Enter");
      await page.getByRole("heading", { name: "Your account" }).waitFor();
      // Who is signed in comes before anything that costs money.
      await page.getByText(name + "@fixture.test", { exact: true }).waitFor();
      assert.equal(await page.locator("form").isVisible(), false);
      assert.equal(await page.locator("[name=password]").inputValue(), "");
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
        true,
      );
    }
    const session = () =>
      fetch(api + "/v1/session", {
        headers: { Authorization: tokens.at(-1) },
      });

    await signIn("web-signout");
    await button("Sign out everywhere").click();
    assert.equal(await page.locator("#sessionOptions").isVisible(), false);
    assert.equal(await page.evaluate(() => document.activeElement.id), "cancelAll");
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await button("Cancel").click();
    assert.equal((await session()).status, 200);
    await button("Sign out everywhere").click();
    await page.keyboard.press("Escape");
    assert.equal(await button("Sign out all devices").isVisible(), false);
    await button("Sign out everywhere").click();
    await page.route(
      "**/v1/logout-all",
      (route) => route.fulfill({ status: 503, json: { error: "temporarily_unavailable" } }),
      { times: 1 },
    );
    await button("Sign out all devices").click();
    await page.getByText(/Could not confirm sign-out/).waitFor();
    assert.equal((await session()).status, 200);
    await button("Sign out all devices").click();
    await page.getByText("Signed out on all devices.", { exact: true }).waitFor();
    assert.equal((await session()).status, 401);
    console.log("PASS account sign-out confirmation, Cancel and Escape");

    await page.goto(api + "/account#plans");
    await page.getByText(/create an account to choose a plan/).waitFor();
    await page.locator("[name=email]").fill("web-buyer@fixture.test");
    await page.locator("[name=password]").fill("wrong-marker");
    await page.keyboard.press("Enter");
    await page.getByText("Check your details or request a new code.").waitFor();
    assert.equal(await page.locator("#account").isVisible(), false);

    // A new customer verifies the address and lands on the plans.
    await page.reload();
    await button("Create account").click();
    await page.locator("[name=email]").fill("web-new@fixture.test");
    await page.locator("[name=password]").fill("password-marker");
    await page.keyboard.press("Enter");
    await page.locator("[name=otp]").fill("123456");
    await page.keyboard.press("Enter");
    await page.getByText("web-new@fixture.test", { exact: true }).waitFor();
    assert.deepEqual(await plans.allInnerTexts(), ["Get Plus", "Get Pro"]);
    await button("Sign out").click();
    await page.getByText("You are signed out.").waitFor();

    await signIn("web-buyer", "/account#plans");
    assert.equal(await page.locator("#plan").innerText(), "Free");
    assert.equal(
      await page.locator("#offer").innerText(),
      "Per month: Plus 25 s of transcription and 4 AI answers, Pro 50 s of transcription and 8 AI answers. Stripe shows the price before you pay.",
    );
    const left = page.locator("#left");
    assert.match(
      await left.innerText(),
      /^Left until [A-Z][a-z]{2} 1, \d{4} \(UTC\): 10 s of transcription\.$/,
    );
    assert.deepEqual(await plans.allInnerTexts(), ["Get Plus", "Get Pro"]);
    assert.equal(await button("Manage billing").isVisible(), false);
    await page.getByText(/your own Claude Code or Codex/).waitFor();
    // The session lives in the page only.
    assert.equal(page.url(), api + "/account#plans");
    assert.deepEqual(
      await page.evaluate(() => [
        localStorage.length,
        sessionStorage.length,
        document.cookie,
      ]),
      [0, 0, ""],
    );
    await button("Get Plus").click();
    await page.waitForURL("https://checkout.stripe.test/**");
    const purchase = page.url();
    assert.equal((await session()).status, 401);

    // Going back shows the form, and signing in again resumes the purchase.
    await page.goBack();
    await page.locator("form").waitFor();
    assert.equal(await page.locator("#account").isVisible(), false);
    await signIn("web-buyer");
    await button("Get Plus").click();
    await page.waitForURL("https://checkout.stripe.test/**");
    assert.equal(page.url(), purchase);
    await signIn("web-buyer");
    await button("Manage billing").click();
    await page.waitForURL("https://billing.stripe.test/**");
    assert.equal((await session()).status, 401);
    console.log(
      "PASS web sign-up, sign-in, purchase, interrupted return and billing",
    );

    await page.setViewportSize({ width: 1280, height: 780 });
    await signIn("web-paid");
    assert.equal(await page.locator("#plan").innerText(), "Plus");
    const term = page.locator("#term");
    assert.match(
      await term.innerText(),
      /^Renews on [A-Z][a-z]{2} \d{1,2}, \d{4} \(UTC\)\.$/,
    );
    assert.match(
      await left.innerText(),
      /: 25 s of transcription and 4 AI answers\.$/,
    );
    assert.equal(await plans.count(), 0);
    assert.equal(await button("Manage billing").isVisible(), true);
    await button("Sign out").click();
    await page.getByText("You are signed out.").waitFor();
    assert.equal(await page.locator("#account").isVisible(), false);
    assert.equal(await page.locator("form").isVisible(), true);
    assert.equal((await session()).status, 401);
    await signIn("web-shared");
    await page.getByText("Someone else pays for this account.").waitFor();
    assert.equal(await plans.count(), 0);
    assert.equal(await button("Manage billing").isVisible(), false);
    console.log("PASS paid and shared accounts, account switch and sign-out");

    // The offer was out of date: the server refuses and the page explains.
    const answer = (path, code, body) =>
      page.route(api + path, (route) =>
        route.fulfill({ status: code, json: body }),
      );
    await answer("/v1/plans", 200, { plans: [], manage: false });
    await signIn("web-late");
    await page.getByText("Plans aren't available yet.").waitFor();
    assert.equal(await term.isVisible(), false);
    assert.equal(await plans.count(), 0);
    await page.unroute(api + "/v1/plans");
    const last = "2027-02-03T23:59:00Z";
    for (const [sale, text, offers, dated = ""] of [
      [
        { plans: [], manage: true, status: "past_due" },
        /last payment failed/,
        0,
      ],
      [
        { plans: [], manage: true, status: "active", endsAt: last },
        /in Manage billing/,
        0,
        "Ends on Feb 3, 2027 (UTC), then Free.",
      ],
      [
        { plans: [], manage: true, status: "trialing", renewsAt: last },
        /in Manage billing/,
        0,
        "Trial ends on Feb 3, 2027 (UTC).",
      ],
      [
        {
          plans: ["plus", "pro"],
          includedSeconds: { plus: 108000, pro: 361859 },
          manage: true,
          status: null,
        },
        /^Transcription per month: Plus 30 h, Pro 100 h 30 min\. Stripe/,
        2,
      ],
      [
        {
          plans: ["plus", "pro"],
          includedSeconds: { plus: 108000, pro: 360000 },
          includedAnswers: { plus: 1, pro: 1500 },
          manage: true,
          status: null,
        },
        /: Plus 30 h of transcription and 1 AI answer, Pro 100 h of transcription and 1,500 AI answers\. Stripe/,
        2,
      ],
      [
        { plans: ["plus"], manage: true, status: "incomplete" },
        /payment isn't finished/,
        1,
      ],
    ]) {
      await answer("/v1/plans", 200, sale);
      await signIn("web-late");
      await page.locator("#offer").filter({ hasText: text }).waitFor();
      assert.equal(await term.innerText(), dated);
      assert.equal(await term.isVisible(), dated !== "");
      assert.equal(await plans.count(), offers);
      assert.equal(await button("Manage billing").isVisible(), true);
      await page.unroute(api + "/v1/plans");
    }
    await signIn("web-late");
    for (const [code, error, text] of [
      [409, "manage_subscription_first", /already have a subscription/],
      [409, "purchase_in_progress", /earlier payment is still open/],
      [429, "retry_later", /Retry in a minute/],
      [503, "temporarily_unavailable", /Service unavailable/],
      [200, undefined, /Service unavailable/],
      [401, "sign_in_again", /Sign in again to continue/],
    ]) {
      await answer(
        "/v1/checkout",
        code,
        error ? { error } : { url: "javascript:alert(1)" },
      );
      await button("Get Pro").click();
      await status.filter({ hasText: text }).waitFor();
      await page.unroute(api + "/v1/checkout");
      if (code !== 401)
        await page.locator("#plans button:enabled").first().waitFor();
    }
    assert.equal(await page.locator("form").isVisible(), true);
    assert.deepEqual(errors, []);
    console.log("PASS refused purchases explain what to do next");
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
