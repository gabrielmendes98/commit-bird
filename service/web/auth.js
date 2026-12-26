"use strict";
const params = new URLSearchParams(location.search);
// The desktop starts sign-in at /authorize. At /account the page itself signs in.
const web = location.pathname === "/account";
const port = Number(params.get("port")),
  state = params.get("state");
let challenge = params.get("challenge");
const form = document.querySelector("form"),
  statusLine = document.querySelector("[role=status]");
const go = document.querySelector("#go"),
  nav = document.querySelector("nav");
const labels = {
  login: "Sign in",
  signup: "Create account",
  recover: "Send reset code",
  confirm: "Verify email",
  reset: "Set new password",
  resend: "Send a new code",
};
const valid = (value) =>
  typeof value === "string" && /^[a-zA-Z0-9_-]{43}$/.test(value);
let action = "login";
function mode(next) {
  action = next;
  go.textContent = labels[next];
  document.querySelector("h1").textContent = labels[next];
  const otp = ["confirm", "reset"].includes(next),
    password = !["recover", "confirm"].includes(next);
  document.querySelector("#pass").hidden = !password;
  document.querySelector("#otp").hidden = !otp;
  form.elements.email.readOnly = otp;
  form.elements.otp.disabled = !otp;
  form.elements.password.disabled = !password;
  form.elements.password.value = "";
  form.elements.password.required = password;
  form.elements.password.autocomplete =
    next === "login" ? "current-password" : "new-password";
  form.elements.password.minLength = next === "login" ? 1 : 8;
  form.elements.otp.required = otp;
  form.elements.otp.value = "";
  statusLine.textContent = otp ? "Enter the code from your email." : "";
  const actions = next === "login" ? ["signup", "recover"] : ["login"];
  if (otp) actions.push("resend");
  nav.querySelectorAll("button").forEach((b) => {
    b.hidden = !actions.includes(b.dataset.mode);
  });
  if (form.elements.email.value && otp) {
    (next === "confirm" ? form.elements.otp : form.elements.password).focus();
  } else {
    form.elements.email.focus();
  }
}
nav.addEventListener("click", (e) => {
  const next = e.target.dataset.mode;
  if (next === "resend") return send(action === "reset" ? "recover" : "resend");
  if (next) mode(next);
});
function resetUnconfirmed() {
  mode("login");
  statusLine.textContent =
    "We couldn't confirm the password change. Wait a minute, then try signing in with your new password or request a new code.";
}
async function send(request) {
  if (go.disabled) return;
  go.disabled = true;
  nav.hidden = true;
  statusLine.textContent = "Please wait…";
  try {
    const { email, password, otp } = form.elements;
    if (web) challenge = await account.prove();
    const body = { action: request, challenge, email: email.value };
    if (["login", "signup", "reset"].includes(request))
      body.password = password.value;
    if (["confirm", "reset"].includes(request)) body.otp = otp.value;
    // Keep the address on screen consistent with the in-flight request.
    email.readOnly = true;
    const res = await fetch("/v1/identity", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      if (request === "reset" && res.status >= 500) return resetUnconfirmed();
      statusLine.textContent =
        res.status === 429
          ? "Too many attempts. Retry in a minute."
          : res.status >= 500
            ? "Service unavailable. Retry shortly."
            : "Check your details or request a new code.";
      return;
    }
    const data = await res.json();
    if (data.sent) {
      const resent = ["confirm", "reset"].includes(action);
      mode(request === "recover" ? "reset" : "confirm");
      if (resent) statusLine.textContent = "Check your email for the new code.";
      return;
    }
    if (!valid(data.code)) throw Error();
    if (web) return await account.open(data.code);
    form.reset();
    form.hidden = true;
    statusLine.textContent = "Returning to Commit Bird…";
    location.replace(
      "http://127.0.0.1:" +
        port +
        "/callback?" +
        new URLSearchParams({ code: data.code, state }),
    );
  } catch {
    if (request === "reset") return resetUnconfirmed();
    statusLine.textContent = "Unable to connect. Check your network and retry.";
  } finally {
    form.elements.email.readOnly = ["confirm", "reset"].includes(action);
    go.disabled = false;
    nav.hidden = form.hidden;
  }
}
form.addEventListener("submit", (e) => {
  e.preventDefault();
  send(action);
});
if (web) {
  mode("login");
} else if (
  !Number.isInteger(port) ||
  port < 1024 ||
  port > 65535 ||
  !valid(state) ||
  !valid(challenge)
) {
  form.hidden = nav.hidden = true;
  statusLine.textContent = "Start sign-in from Commit Bird on this computer.";
} else {
  mode("login");
}
