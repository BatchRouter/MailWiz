# Sign in to Gmail and Outlook

For calendar access, use [Calendar sync](calendar-sync.md) and its separate permissions. Mail access alone cannot refresh events.

Open **Accounts** and enter the full email address first. MailWiz suggests Gmail, Outlook, iCloud, Yahoo or Fastmail for recognized domains using a local list. The six provider choices remain available. Override a suggestion for a custom domain or choose **Custom** for another IMAP server. Changing provider keeps the address and clears credentials and server overrides.

Typing an address and importing a file both run locally. MailWiz contacts the mail service when you explicitly choose **Connect account** or **Continue with Google/Microsoft**. Setup and help links open their own sites when clicked. In demo mode you can explore setup with sample data. The file picker and connections are disabled. Start MailWiz normally to connect or import credentials.

| Account | First choice in this preview | What you need |
| --- | --- | --- |
| Gmail | App password | A Google account with 2-Step Verification and app passwords enabled |
| Gmail via browser | Sign in with Google | A Google Desktop app registration |
| Outlook.com or Microsoft 365 | Continue with Microsoft | A Microsoft Entra desktop application ID and delegated mail access |

For browser sign-in, a desktop registration identifies the app to the provider. The public preview needs your own registration. If your organization provides a MailWiz build with its registration included, enter your email address and choose **Continue with Google** or **Continue with Microsoft**. Enter your personal account password only on the provider's own website.

## Gmail in a few steps

1. Type your Gmail address and check that **Gmail** is selected. The preview selects **App password** automatically.
2. With 2-Step Verification enabled, follow **Create app password** to your [Google Account](https://myaccount.google.com/apppasswords). Name it MailWiz and copy the generated 16 characters.
3. Paste the app password in the masked field and choose **Connect account**. MailWiz accepts the spaces Google uses to group characters. It checks the mailbox over TLS before starting the session.
4. Sign out in **Accounts** to clear the session. Revoke the app password in Google Account settings if you stop using it or suspect exposure.

Google recommends browser sign-in where available. App passwords may be unavailable on managed accounts, with security-key-only 2-Step Verification or with Advanced Protection. If your account requires browser sign-in, choose **Sign in with Google** and follow the steps below. Keep your Google account protections enabled. [Google app password guidance](https://support.google.com/accounts/answer/185833)

## Browser sign-in

1. Enter your email address. Choose **Gmail → Sign in with Google** or **Outlook**. The first screen shows setup options for the selected provider.
2. If the screen asks for a registration, choose **Import Google Desktop JSON** or **Import Entra manifest**. For manual entry, paste the Microsoft client ID directly or expand **Enter client details manually** for Google. Review the public ID against a trusted registration. Correct an invalid ID to enable the Continue button.
3. Choose **Continue with Google** or **Continue with Microsoft**. Pick the same address in the system browser and finish consent within three minutes. Return to MailWiz to check the mailbox result.

**Server details** shows the incoming and outgoing endpoints for each preset. Custom servers always show the editable addresses. A failed file import clears the previous registration in the form. Select a replacement file before continuing.

MailWiz checks the sender address and both server settings before opening the browser. The delivery worker checks the full preset again before using an access token. Select the original provider again if you see an unexpected server or username in a saved profile.

MailWiz checks the registration format before launching your browser. The provider verifies the actual registration and permissions. If a connection fails, your public client ID and mailbox address remain in the form for another attempt. Re-enter any masked values. Leaving Accounts clears the form. Closing the browser tab alone can leave a pending attempt for up to three minutes. You can close MailWiz during sign-in. A new attempt starts with a new browser session.

### Stay signed in this session

The checkbox starts off for each address and each connection. Leave it off to use a single access token. When that token expires, open **Accounts** to sign in again. App passwords have their own provider rules.

For a long work session, select **Stay signed in this session** before continuing in your browser. This asks for permission to renew access. Google may show a fresh consent screen. Microsoft may ask for permission to maintain access. Your provider can decline renewal or issue only a short-lived access token.

MailWiz checks the access token before a mailbox operation. It can ask the same provider for a replacement in the final minute of the token lifetime. Optional interval checks can also trigger renewal. Renewal cannot send a message or retry a submission. If access was revoked, renewal failed or an account policy changed, sign in again from **Accounts**. For an interrupted send, check delivery with your provider before taking any further action.

**Sign out**, **Forget** and closing MailWiz release the local session. By default, MailWiz keeps renewal credentials in memory only. On Windows, saving sign-in takes a separate confirmation after you connect. Browser cookies and previously approved permissions are separate. To withdraw provider consent, visit [Google account connections](https://myaccount.google.com/connections) or the [Microsoft consent portal](https://account.live.com/consent/Manage). For a managed mailbox, follow your organization’s guidance.

### Remember a sign-in on Windows

1. Connect the mailbox first. For browser sign-in, choose **Stay signed in this session** during setup. The provider must allow renewal and issue a refresh token. You can also use an app password on a supported preset. Custom servers use session sign-in only.
2. Open **Accounts** and find the connected address. On an eligible Windows account, choose **Remember on this PC…**. Read the privacy notice and choose **Save sign-in**. Choose **Cancel** to keep access in memory for this session. Saving is off by default.
3. When you reopen MailWiz, choose **Connect saved account** on that address. MailWiz waits for your click after each restart. **Sign-in options** lets you review the settings or authorize again if your provider requires it. A failed or interrupted browser renewal can leave the saved sign-in unusable. Remove it and authorize again. A successful manual connection replaces the previous saved sign-in with a session. Choose **Remember on this PC…** again to save the new sign-in.
4. Choose **Remove saved sign-in** to delete the saved access even if the account is disconnected. **Sign out** and **Forget** also remove it. If Windows reports a removal problem, the local session still ends when you sign out or forget an account. MailWiz keeps the account visible so you can retry removal before leaving the device. Provider permissions and browser cookies are separate.

MailWiz saves an app password or renewal credentials in Windows Credential Manager for the current Windows user. Other programs running as this user may read the saved sign-in. On a shared computer, use your own Windows login or leave this option off. The mailbox profile contains a reference to the saved sign-in. Closing the window keeps the saved access until you sign out or remove it. The macOS and Linux previews use session credentials only.

### Reconnect or forget an account

After a successful browser authorization and mailbox connection, MailWiz remembers the public client ID with the account settings. These settings survive a restart when you use a saved profile. Temporary sessions lose them on close.

- On a disconnected Outlook account without a saved Windows sign-in, choose **Continue with Microsoft** to reopen your browser in one click. This requires the original server preset and either an intact saved ID or a bundled registration with no previous ID on file.
- **Continue with Google** can also appear on signed-out accounts that used a complete bundled registration. For a personal Google registration, choose **Reconnect** and select the JSON again if Google issued a desktop secret.
- Choose **Sign-in options** to review setup or request session renewal. The Google and Microsoft buttons start each new browser authorization with renewal off. If an account needs review, choose **Reconnect**. Only matching Google and Microsoft browser presets can restore an ID. If this build now has its own registration, review the sign-in form before authorizing a change.
- While a form is in progress, finish it or choose **Clear form** to switch accounts. Clearing the form discards its temporary inputs. Signing out of another address preserves your setup.

**Sign out** ends the session. **Forget** removes the saved account and its public ID while keeping downloaded mail. MailWiz keeps app passwords, desktop secrets, bearer tokens and imported JSON out of the mailbox profile.

## Gmail and Google Workspace

1. Open [Google Cloud clients](https://console.cloud.google.com/auth/clients). In your project, configure the OAuth consent screen and audience. For an external app in testing, add the Google account as a test user. Create an OAuth client with the **Desktop app** type.
2. Download the Desktop app client JSON from Google Cloud. In MailWiz, choose **Import Google Desktop JSON** and select that file from a trusted local folder. Check the client ID against your project before proceeding. MailWiz reads up to 64 KiB, extracts the ID and desktop secret, and uses its own Google endpoints. Your original JSON stays where you selected it. Keep it private.
3. Under **Enter client details manually**, enter the client ID ending in `.apps.googleusercontent.com`. If Google issued a client secret for this desktop registration, enter it in the masked Google field. Use the same registration for both values.
4. Allow the desktop loopback return to `http://127.0.0.1:<temporary port>/`. The app requests `https://mail.google.com/`, Google's full mail scope for IMAP and SMTP. Review the broad access shown on the consent screen. Public distribution with this restricted scope requires provider verification and may require a security assessment.
5. Use IMAP `imap.gmail.com` on port 993 and SMTP `smtp.gmail.com` on port 465 with implicit TLS. Workspace policies can limit mail access.

[Google desktop OAuth steps](https://developers.google.com/identity/protocols/oauth2/native-app) · [Gmail XOAUTH2 and verification](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) · [Mail server settings](https://developers.google.com/workspace/gmail/imap/imap-smtp)

## Outlook.com and Microsoft 365

1. Open [Microsoft Entra](https://entra.microsoft.com/), choose **Entra ID → App registrations → New registration** and register an app supporting **Accounts in any organizational directory and personal Microsoft accounts** to support both through the common endpoint. Your organization may require administrator consent.
2. Under **Authentication**, add the **Mobile and desktop applications** platform and register `http://localhost` for system-browser redirects. MailWiz chooses an available port for each session. The application uses the public native client authorization code flow with PKCE.
3. Add delegated Exchange Online permissions `IMAP.AccessAsUser.All` and `SMTP.Send`. The authorization request uses `https://outlook.office.com/IMAP.AccessAsUser.All` and `https://outlook.office.com/SMTP.Send`. A successful browser exchange still requires IMAP access and SMTP AUTH to be available for the mailbox.
4. Check whether IMAP is enabled for your account. Outlook.com uses `outlook.office365.com` on 993 and `smtp-mail.outlook.com` on 587 with required STARTTLS. Microsoft 365 uses `smtp.office365.com` on 587. If your organization disables either protocol, follow your administrator’s email access policy.

To fill in the ID, copy **Application (client) ID** from **Overview**. Alternatively, download the application's [Microsoft Graph manifest](https://learn.microsoft.com/en-us/entra/identity-platform/reference-microsoft-graph-app-manifest) as JSON. Choose **Import Entra manifest** in MailWiz, then check the ID against **Overview**. Use only a trusted local file up to 64 KiB. MailWiz requires a desktop loopback entry of `http://localhost` or `http://localhost/` under `publicClient.redirectUris`. If `signInAudience` is present it must support the common sign-in endpoint. Only the public `appId` fills the form. The sign-in endpoints, redirect address, mail servers and permissions come from MailWiz. Importing the manifest starts no sign-in or permission request.

[Microsoft desktop registration](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-registration) · [Delegated Exchange permissions](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) · [Outlook.com settings](https://support.microsoft.com/en-us/outlook/pop-imap-and-smtp-settings-for-outlook-com) · [Exchange SMTP policy](https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/authenticated-client-smtp-submission)

## Build and integration

The local listener accepts a single bodyless browser redirect. It ignores redirects with a declared body, transfer encoding or malformed percent escapes. A valid callback can still complete that attempt within the original time limit.

The project owner can supply registered desktop IDs through `MAILWIZ_GOOGLE_CLIENT_ID` and `MAILWIZ_MICROSOFT_CLIENT_ID` when compiling. Google desktop registrations can also supply `MAILWIZ_GOOGLE_CLIENT_SECRET`. Every compiled-in value is public to anyone who can inspect the executable. Use only a registration intended for native public distribution. Keep web app secrets, private keys, provider credentials and access tokens out of builds, source and logs. A runtime client ID always selects its own registration. A blank ID selects the compiled default.

`mailwiz_signin::configured(microsoft)` checks the compiled ID format. A value of true says only that the ID has the expected shape. Verification, consent and provider policies apply at sign-in. Preflight with `mailwiz_signin::validate(microsoft, email, client_id, google_secret)`, then use `Session::authorize(microsoft, email, client_id, google_secret, renew)` on a worker. Set `renew` only for explicit per-attempt consent. Validate the complete server preset before calling `session.credential(Some(microsoft), email)` on the worker. Requests must match the original provider and exact mailbox address. The IMAP service verifies the mailbox against the selected browser grant. The API also supports `Session::password` with `credential(None, email)` for app passwords. The original `authorize` function returns a single access token with renewal disabled. Clear the session on changes to the account, host, port or authentication method. Custom hosts must use their own credentials.

Each attempt binds a fresh IPv4 loopback port before opening the default browser. Native OAuth uses a random session state and SHA-256 PKCE. The callback verifies the expected host, root path, request method, single-use state, unambiguous fields and provider issuer when supplied. Each connection has a two-second read limit and a 16 KiB request cap. The three-minute listener closes before the token POST. The exchange uses a fixed HTTPS endpoint with redirects disabled, a 25-second timeout and a 64 KiB response limit. By default MailWiz requests Google online access and the two Microsoft mail permissions. It discards any unexpected refresh token. Opting in selects `access_type=offline` with `prompt=consent` on Google or adds `offline_access` to the Microsoft consent request. Both use the same fixed token endpoint for renewal as for the original code exchange. The renewal POST asks for the original grant and passes no new scopes.

The client uses the provider’s declared access lifetime and checks elapsed time against both the monotonic and wall clocks. Renewal starts at most one minute early, capped at one quarter of the lifetime. Without timing information or a refresh token, an access token can be used until expiry or server rejection. All workers for a mailbox share the current grant. A replacement refresh token supersedes the prior one. An omitted replacement keeps the current refresh token when the provider gives a new lifetime. A failed renewal drops the renewal credentials and requires a fresh connection. Sessions hold the registration secret only if needed for renewal. No mail operation triggers interactive consent automatically.

[Google Desktop token responses and renewal](https://developers.google.com/identity/protocols/oauth2/native-app) · [Microsoft refresh token rotation](https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens) · [Native OAuth best practices](https://www.rfc-editor.org/rfc/rfc8252.html) · [OAuth security best practices](https://www.rfc-editor.org/rfc/rfc9700.html) · [Microsoft authorization code flow](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow)

## Troubleshooting and verification

- If the system browser stays on a blank tab, check that localhost resolves to the local computer and that local security software allows the browser to reach the temporary port. A retry generates a new sign-in URL.
- If consent is refused, check the selected test user, allowed audiences and provider restrictions. If token exchange fails, check that the registration is for a desktop application and that the Google registration fields are paired correctly. A successful browser consent followed by a mailbox error can indicate an address mismatch, missing permission, or blocked IMAP or SMTP.
- From the repository root, run `cargo test --locked --manifest-path crates/signin/Cargo.toml`. Tests use synthetic accounts, local browser callbacks and simulated provider token responses. For the desktop form, also run `cargo test --locked -- accounts::tests`. The suites check both providers, registration imports, saved account matching, English and Swedish layouts, the code verifier, exact redirect, malformed callbacks, expiration, per-provider offline consent, token rotation, concurrent access, mailbox isolation and redacted errors.
- Live consent, provider approval and real mailbox access require a registered desktop application and a test mailbox. The offline checks exercise protocol behavior on this computer.
