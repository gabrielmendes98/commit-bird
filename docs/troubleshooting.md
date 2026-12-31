# Commit Bird troubleshooting

Before switching profiles, reinstalling or restarting, end the meeting and save any open work. Use the [sample meeting](commit-bird-onboarding.md) to check the interface without sending audio to a provider.

## The app is waiting for permissions

Select **Open privacy settings** on the launch screen. On Windows, check microphone access for the device, apps and desktop apps. On Mac, check the permissions named on the screen for Commit Bird and allow the helper when prompted. If macOS requests a restart, quit and reopen the app first. Select **Check again**. If the computer is managed and a required permission is restricted, contact its administrator.

## The transcript is empty

1. Open **Settings → Meeting and overlay → Audio checks → Quick check**. Test the microphone and system sound separately with **Test audio**. Speak for the microphone test and play a short clip for system sound. Check the meter and the selected input and output devices.
2. For a silent meter, check mute, permissions and device selection. Try the device again after reconnecting a headset. On Mac, microphone capture requires macOS 15 or later.
3. If the meter moves, check **Meeting audio language** and **Speech provider**. A successful audio test only checks local capture. Start listening with consent to test transcription. On a supported Mac, on-device speech may need a language model download and **Speech access**.
4. Save changes and select **Test connection** under **Settings → Transcription**. OpenAI and Groq check whether the saved key can access the selected model. Restricted keys can allow transcription while denying model lookup. A successful lookup leaves remaining quota unknown. On-device and included providers check local readiness or signed-in access.
5. For an optional end-to-end cloud check, choose **Test audio…** and review the prompt. **Send silence** sends one second of generated silence to the configured provider. Charges may apply. Choose **Cancel** before sending to avoid the request. Cancelling after sending cannot undo usage.
6. For OpenAI or Groq, verify the transcription key belongs to the selected service. An assistant key and a coding subscription do not supply this key. Commit Bird never automatically redirects failed included transcription to another provider.

If capture stops, read the provider message before retrying. For an invalid key or denied access, check **Settings → Transcription → Transcription API key**. For **Too many requests**, wait before resuming. For **API quota exhausted**, check the API project’s credit balance and spending limit. Repeating a local device check cannot fix an account limit. For repeated phrases, see [audio troubleshooting](commit-bird-audio.md#repeated-or-missing-speech).

## I can't sign in or the code expired

Included transcription requires a configured Commit Bird service. The repository contains the beta implementation and [local evidence](specs/account-evidence.md). A live service and real mail delivery still require verification.

- From **Settings → Transcription**, select **Sign in or create account**. Complete the browser step on the same computer. Use **Send a new code** for a new verification or reset code. To change the email address, use **Back to sign in**.
- If the browser returns to an expired desktop request, cancel the pending sign-in and start again from the desktop. Never paste a callback URL, verification code or password into a support request.
- If the browser cannot confirm a password change, wait one minute and try the new password. If that fails, select **Forgot password?** and request another code. Verification signs out earlier sessions even if the final reply never arrives.
- For a connection error, reconnect and choose **Refresh usage**. A failed connection keeps the saved login available for another attempt.
- If Commit Bird asks you to sign in again and still shows your account, finish active work and select **Sign out and restart**. After restart, return to **Settings → Transcription** and sign in with the same identity to reopen your profile.
- For an inaccessible credential store, unlock your Windows or Mac user session and retry. If sign-out could not remove the saved login, select **Sign out and restart** again after unlocking. Keep the existing profile intact.
- If meetings seem to be missing after sign-in, check the displayed account. **Keep separate** starts a different profile. **Link this profile** connects the existing local profile to that identity. Use **Sign out and restart** to switch. Account deletion revokes hosted access, so export wanted data before confirming it. A confirmed deletion can finish after a provider outage even if you sign out. If you manage billing for another account, transfer that responsibility before deleting yours.

## Access, payment or assistant issues

Select **Refresh usage** in **Settings → Transcription**. Check the remaining time and UTC reset date. On Free the time resets on the first of the month, on a paid plan at each renewal. If it runs out, wait for the reset or explicitly choose another supported provider. Very short pieces of speech count as five seconds, so the time can drop slightly faster than the clock. For an unavailable service, retry after reconnecting. For a rate limit, wait a minute before retrying.

The same place shows your plan, when it renews or ends and who pays for it. The free beta sells no plans, so it says that plans aren't available yet. Once the service offers them, choose **Get Plus** or **Get Pro** to pay on a Stripe page in your browser. The plan changes once Stripe confirms the payment. Commit Bird checks this when you come back to the app. If the plan is still missing after a minute, select **Refresh usage**.

| Message | What to do |
| --- | --- |
| The last payment for your plan failed | Update your card in **Manage billing**. Until the payment works, you can only use what was left from the last paid month. |
| Your plan stopped because a payment failed | Open **Manage billing** and check the unpaid invoice. |
| Ends on a date, then Free | The plan was cancelled and keeps working until that day. Open **Manage billing** to change this. |
| Your payment isn't finished | Choose the same plan again. It opens the same payment page. |
| Included transcription is used up | Wait for the reset date or choose another speech provider. This is not a payment problem. |
| Included AI answers are used up | Wait for the reset date, look at the other plan or choose another provider in **Settings → AI agent**. Nothing is charged on top. |
| Your plan has no AI answers | The Free plan has none. Choose a paid plan, or your own provider in **Settings → AI agent**. |
| A meeting this long needs more AI answers than you have left | A long transcript is read in parts, and each part is one answer. Combining them is one more. Nothing was used. Wait for the reset date or choose another provider. |
| This answer was cut off at its length limit | Ask a narrower question or for a shorter answer. For notes or a long list of tickets, choose another provider. |
| A message about your assistant key or provider quota | Check your own provider account. It is separate from your Commit Bird plan. |

If a checkout fails or a payment appears without access, avoid submitting another payment. Confirm the product and account shown on the receipt and use a verified support channel. Provide only the transaction reference and date. Never send card details, credentials or the full receipt.

Transcription-only setup does not configure an assistant. To use questions or generated notes, check **Settings → AI agent**. There you can choose your own provider, or **Commit Bird · Included** if your plan has AI answers. One answer is one question, one screenshot, or one pass over a transcript for notes or tickets. Automatic answers count too. Code changes require your own eligible Claude Code or Codex subscription. Check the signed-in provider separately from Commit Bird and GitHub.

## An installer or update shows a warning

Stop if the package is unsigned, withdrawn, incompatible, or fails verification. Check the platform and version in **Settings → Updates**. On a Mac, check the chip in **About This Mac**. Use the [verified upgrade and recovery procedure](desktop-updates.md) before replacing software or restoring a profile. A source archive and an unsigned preview are for development. They do not establish publisher identity.

## Review and save a support report

1. Open **Settings → Updates** to see the build version and platform.
2. Choose **Preview report**. The snapshot contains the build, platform, operation, error category and a random reference ID. The ID identifies this snapshot only. It is independent of your account and meeting IDs.
3. Choose **Cancel** to discard the preview or **Save report** to write the reviewed fields to a JSON file in the current profile’s `support` folder. Select **Show in folder** to find it.
4. Open the file locally before sharing it. The app does not upload it. Delete the file when no longer needed. If you close a saved preview with **Done**, the local copy stays in place.

For a report with device checks, start a new preview in **Settings → Diagnostics**. It includes fixed result categories for microphone, output, transcription, assistant, mouse and headset. Device names and IDs stay out of the report. Finish or cancel any existing preview first.

A report describes the current state. It contains no logs, meeting text, audio, screenshots, paths, credentials or raw error messages. If an issue has cleared, the report may no longer show it.
