"use strict";
const params = new URLSearchParams(location.search);
const port = Number(params.get("port")),
  state = params.get("state"),
  challenge = params.get("challenge");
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
const valid = (value) => /^[a-zA-Z0-9_-]{43}$/.test(value);
let action = "login";
function mode(next) {
  action = next;
  go.textContent = labels[next];
  document.querySelector("h1").textContent = labels[next];
  const otp = ["confirm", "reset"].includes(next),
    password = !["recover", "confirm"].includes(next);
  document.querySelector("#pass").hidden = !password;
  document.querySelector("#otp").hidden = !otp;
  form.elements.password.value = "";
  form.elements.password.required = password;
  form.elements.password.autocomplete =
    next === "login" ? "current-password" : "new-password";
  form.elements.password.minLength = next === "login" ? 1 : 8;
  form.elements.otp.required = otp;
  form.elements.otp.value = "";
  statusLine.textContent = otp ? "Enter the code from your email." : "";
  nav
    .querySelectorAll("button")
    .forEach(
      (b) =>
        (b.hidden = !(next === "login"
          ? ["signup", "recover"].includes(b.dataset.mode)
          : b.dataset.mode === "login" ||
            (next === "confirm" && b.dataset.mode === "resend") ||
            (next === "reset" && b.dataset.mode === "recover"))),
    );
}
nav.addEventListener("click", (e) => {
  const next = e.target.dataset.mode;
  if (next === "resend") return send(next);
  if (next) mode(next);
});
async function send(request) {
  if (go.disabled) return;
  go.disabled = true;
  nav.hidden = true;
  statusLine.textContent = "Please wait…";
  try {
    const body = {
      action: request,
      challenge,
      ...Object.fromEntries(new FormData(form)),
    };
    const res = await fetch("/v1/identity", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      statusLine.textContent =
        res.status === 429
          ? "Too many attempts. Retry in a minute."
          : res.status >= 500
            ? "Service unavailable. Retry shortly."
            : "Check your details or request a new code.";
      return;
    }
    const data = await res.json();
    if (data.sent) return mode(request === "recover" ? "reset" : "confirm");
    if (!valid(data.code)) throw Error();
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
    statusLine.textContent = "Unable to connect. Check your network and retry.";
  } finally {
    go.disabled = false;
    nav.hidden = form.hidden;
  }
}
form.addEventListener("submit", (e) => {
  e.preventDefault();
  send(action);
});
if (
  !Number.isInteger(port) ||
  port < 1024 ||
  port > 65535 ||
  !valid(state) ||
  !valid(challenge)
) {
  form.hidden = nav.hidden = true;
  statusLine.textContent = "Start sign-in from Commit Bird on this computer.";
}
