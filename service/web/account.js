"use strict";
// The page at /account. auth.js runs the form. The session stays in memory and
// ends on sign-out or before leaving for Stripe, so the browser stores nothing.
const account = (() => {
  const part = (id) => document.getElementById(id);
  const panel = part("account"),
    heading = document.querySelector("h1");
  const messages = {
    billing_not_enabled: "Plans aren't available yet.",
    manage_subscription_first:
      "You already have a subscription. Change it in Manage billing.",
    nothing_to_manage: "There is nothing to manage yet.",
    owner_only: "Someone else pays for this account.",
    purchase_in_progress:
      "An earlier payment is still open. Choose the same plan to finish it, or try again later.",
    retry_later: "Too many attempts. Retry in a minute.",
  };
  const payments = {
    incomplete:
      "Your payment isn't finished. Choose the same plan to finish it.",
    past_due: "The last payment failed. Update your card in Manage billing.",
    paused: "Your subscription is paused. Check it in Manage billing.",
    unpaid:
      "Your plan stopped because a payment failed. Check it in Manage billing.",
  };
  const title = (plan) => plan.charAt(0).toUpperCase() + plan.slice(1);
  const day = (at) =>
    new Date(at).toLocaleDateString("en-US", {
      day: "numeric",
      month: "short",
      timeZone: "UTC",
      year: "numeric",
    }) + " (UTC)";
  function term({ status, renewsAt, endsAt }) {
    if (endsAt) return `Ends on ${day(endsAt)}, then Free.`;
    if (!renewsAt) return "";
    return status === "trialing"
      ? `Trial ends on ${day(renewsAt)}.`
      : `Renews on ${day(renewsAt)}.`;
  }
  function length(seconds) {
    const hours = Math.floor(seconds / 3600),
      minutes = Math.floor((seconds % 3600) / 60);
    if (seconds < 60) return seconds + " s";
    return [hours && hours + " h", minutes && minutes + " min"]
      .filter(Boolean)
      .join(" ");
  }
  const answers = (n) =>
    `${n.toLocaleString("en-US")} AI answer${n === 1 ? "" : "s"}`;
  function included({ plans, includedSeconds, includedAnswers }) {
    if (!includedAnswers) {
      const each = plans.map(
        (p) => `${title(p)} ${length(includedSeconds[p])}`,
      );
      return `Transcription per month: ${each.join(", ")}.`;
    }
    const each = plans.map(
      (p) =>
        `${title(p)} ${length(includedSeconds[p])} of transcription and ${answers(includedAnswers[p])}`,
    );
    return `Per month: ${each.join(", ")}.`;
  }
  // Free has no AI answers. Nothing is said about them where they are off.
  function left(access) {
    const rest = [length(access.remainingSeconds) + " of transcription"];
    if (access.includedAnswers) rest.push(answers(access.remainingAnswers));
    return `Left until ${day(access.resetsAt)}: ${rest.join(" and ")}.`;
  }
  let token = null,
    verifier = "";

  function base64url(bytes) {
    return btoa(String.fromCharCode(...bytes))
      .replaceAll("+", "-")
      .replaceAll("/", "_")
      .replaceAll("=", "");
  }
  // Proves to the exchange that this page started the sign-in.
  async function prove() {
    verifier = base64url(crypto.getRandomValues(new Uint8Array(32)));
    const digest = await crypto.subtle.digest(
      "SHA-256",
      new TextEncoder().encode(verifier),
    );
    return base64url(new Uint8Array(digest));
  }
  async function call(method, path, body) {
    const headers = { "Content-Type": "application/json" };
    if (path === "/v1/logout-all") headers["X-Confirm-Sign-Out"] = "all-devices";
    if (token) headers.Authorization = "Bearer " + token;
    const res = await fetch(path, {
      method,
      headers,
      body: body && JSON.stringify(body),
      keepalive: true,
    });
    if (res.status === 204) return null;
    const data = await res.json();
    if (!res.ok)
      throw Object.assign(Error(), { status: res.status, code: data.error });
    return data;
  }
  async function show() {
    const [{ access }, sale] = await Promise.all([
      call("GET", "/v1/session"),
      call("GET", "/v1/plans"),
    ]);
    part("who").textContent = access.email;
    part("plan").textContent = title(access.plan);
    part("term").textContent = term(sale);
    part("left").textContent = left(access);
    part("term").hidden = !term(sale);
    part("offer").textContent =
      payments[sale.status] ||
      (sale.plans.length
        ? included(sale) + " Stripe shows the price before you pay."
        : !access.billingOwner
          ? messages.owner_only
          : sale.manage
            ? "Change or cancel your plan in Manage billing."
            : messages.billing_not_enabled);
    part("plans").replaceChildren(
      ...sale.plans.map((plan) => {
        const button = document.createElement("button");
        button.className = "action";
        button.textContent = "Get " + title(plan);
        button.addEventListener("click", () => leave("/v1/checkout", { plan }));
        return button;
      }),
    );
    part("manage").hidden = !sale.manage;
  }
  async function end() {
    const ending = token && call("POST", "/v1/logout");
    token = null;
    // The session also expires on its own if this request is lost.
    await Promise.resolve(ending).catch(() => {});
  }
  function signedOut(message) {
    token = null;
    confirmAll(false);
    panel.hidden = true;
    form.hidden = nav.hidden = part("intro").hidden = false;
    mode("login");
    statusLine.textContent = message;
  }
  async function open(code) {
    try {
      token = (await call("POST", "/v1/exchange", { code, verifier })).token;
      await show();
    } catch (problem) {
      await end();
      throw problem;
    }
    form.reset();
    form.hidden = part("intro").hidden = true;
    panel.hidden = false;
    statusLine.textContent = "";
    heading.textContent = "Your account";
    heading.focus();
  }
  function busy(on) {
    panel.querySelectorAll("button").forEach((b) => (b.disabled = on));
  }
  // Ask for a Stripe link, end this session and follow the link.
  async function leave(path, body) {
    busy(true);
    statusLine.textContent = "Opening Stripe…";
    try {
      const { url } = await call("POST", path, body);
      if (new URL(url).protocol !== "https:") throw Error();
      await end();
      location.assign(url);
    } catch (problem) {
      busy(false);
      if (problem.status === 401)
        return signedOut("Sign in again to continue.");
      statusLine.textContent =
        messages[problem.code] || "Service unavailable. Retry shortly.";
      // The offer was out of date, for example after a payment elsewhere.
      if (problem.status === 409) await show().catch(() => {});
    }
  }
  function confirmAll(on) {
    part("confirmAll").hidden = !on;
    part("allDevices").setAttribute("aria-expanded", String(on));
    if (on) part("cancelAll").focus();
  }
  part("allDevices").addEventListener("click", () => {
    confirmAll(part("confirmAll").hidden);
  });
  function cancelAll() {
    confirmAll(false);
    part("allDevices").focus();
  }
  part("cancelAll").addEventListener("click", cancelAll);
  panel.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !part("confirmAll").hidden && !part("endAll").disabled)
      cancelAll();
  });
  part("endAll").addEventListener("click", async () => {
    busy(true);
    try {
      await call("POST", "/v1/logout-all");
      signedOut("Signed out on all devices.");
      heading.focus();
    } catch (problem) {
      if (problem.status === 401)
        return signedOut("Sign in again to confirm sign-out on all devices.");
      statusLine.textContent = "Could not confirm sign-out on all devices. Please retry.";
    } finally {
      busy(false);
    }
  });
  part("manage").addEventListener("click", () => leave("/v1/portal", {}));
  part("leave").addEventListener("click", async () => {
    busy(true);
    await end();
    busy(false);
    signedOut("You are signed out.");
  });
  // Going back from Stripe can restore this page after its session ended.
  addEventListener("pageshow", (e) => {
    if (e.persisted) location.reload();
  });
  function showIntro() {
    part("intro").textContent =
      location.hash === "#plans"
        ? "Sign in or create an account to choose a plan. Stripe shows the price before you pay."
        : "Sign in to see your plan, manage billing or sign out on all devices.";
  }
  if (web) {
    showIntro();
    addEventListener("hashchange", showIntro);
  }
  return { prove, open };
})();
