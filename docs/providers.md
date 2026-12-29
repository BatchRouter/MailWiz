# Sign in to Gmail and Outlook

Choose **Google** or **Microsoft** in Accounts, enter your mailbox address and start sign-in. Finish consent in your usual browser within three minutes. Pick the same address you entered in MailWiz. The browser sends the result to this computer and displays a short message. Return to MailWiz for the result of the token exchange and the mailbox connection.

**This developer preview needs a provider registration.** A release without a bundled registration asks for the desktop application ID. Google can also require the desktop application secret. These values belong to the desktop app. Enter your personal sign-in details only on your provider’s own website. A registered test user can try a locally registered app while public approval is pending.

The OAuth session lasts until you close the app, clear the session or the provider expires the access token. Sign in again to renew access. The sign-in crate keeps zero credentials on disk. A successful authorization leaves IMAP and SMTP subject to the selected mailbox's permissions.

## Gmail and Google Workspace

1. In a Google Cloud project, configure the OAuth consent screen and audience. For an external app in testing, add the Google account as a test user. Create an OAuth client with the **Desktop app** type.
2. Enter the client ID ending in `.apps.googleusercontent.com`. If Google issued a client secret for this desktop registration, enter it in the masked Google field. Use the same registration for both values.
3. Allow the desktop loopback return to `http://127.0.0.1:<temporary port>/`. The app requests `https://mail.google.com/`, Google's full mail scope for IMAP and SMTP. Review the broad access shown on the consent screen. Public distribution with this restricted scope requires provider verification and may require a security assessment.
4. Use IMAP `imap.gmail.com` on port 993 and SMTP `smtp.gmail.com` on port 465 with implicit TLS. Workspace policies can limit mail access.

[Google desktop OAuth steps](https://developers.google.com/identity/protocols/oauth2/native-app) · [Gmail XOAUTH2 and verification](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) · [Mail server settings](https://developers.google.com/workspace/gmail/imap/imap-smtp)

## Outlook.com and Microsoft 365

1. In Microsoft Entra, register an app supporting **Accounts in any organizational directory and personal Microsoft accounts** to support both through the common endpoint. Your organization may require administrator consent.
2. Under **Authentication**, add the **Mobile and desktop applications** platform and register `http://localhost` for system-browser redirects. MailWiz chooses an available port for each session. The application uses the public native client authorization code flow with PKCE. The Microsoft provider takes only the Application (client) ID, a GUID.
3. Add delegated Exchange Online permissions `IMAP.AccessAsUser.All` and `SMTP.Send`. The authorization request uses `https://outlook.office.com/IMAP.AccessAsUser.All` and `https://outlook.office.com/SMTP.Send`. A successful browser exchange still requires IMAP access and SMTP AUTH to be available for the mailbox.
4. Check whether IMAP is enabled for your account. Outlook.com uses `outlook.office365.com` on 993 and `smtp-mail.outlook.com` on 587 with required STARTTLS. Microsoft 365 uses `smtp.office365.com` on 587. If your organization disables either protocol, follow your administrator’s email access policy.

[Microsoft desktop registration](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-registration) · [Delegated Exchange permissions](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) · [Outlook.com settings](https://support.microsoft.com/en-us/outlook/pop-imap-and-smtp-settings-for-outlook-com) · [Exchange SMTP policy](https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/authenticated-client-smtp-submission)

## Build and integration

The project owner can supply registered desktop IDs through `MAILWIZ_GOOGLE_CLIENT_ID` and `MAILWIZ_MICROSOFT_CLIENT_ID` when compiling. Google desktop registrations can also supply `MAILWIZ_GOOGLE_CLIENT_SECRET`. Every compiled-in value is public to anyone who can inspect the executable. Use only a registration intended for native public distribution. Keep web app secrets, private keys, provider credentials and access tokens out of builds, source and logs. A runtime client ID always selects its own registration. A blank ID selects the compiled default.

`mailwiz_signin::configured(microsoft)` checks the compiled ID format. A value of true says only that the ID has the expected shape. Verification, consent and provider policies apply at sign-in. Call `authorize(microsoft, email, client_id, google_secret)` on a worker. It returns a short-lived access token for the selected provider. Tie it to that mailbox and the preset TLS endpoints. Clear the session on changes to the account, host, port or authentication method. Custom hosts must use their own credentials.

Each attempt binds a fresh IPv4 loopback port before opening the default browser. Native OAuth uses a random session state and SHA-256 PKCE. The callback verifies the expected host, root path, request method, single-use state, unambiguous fields and provider issuer when supplied. Each connection has a two-second read limit and a 16 KiB request cap. The three-minute listener closes before the token POST. The exchange uses a fixed HTTPS endpoint with redirects disabled, a 25-second timeout and a 64 KiB response limit. The resulting bearer access token stays in the application session. The sign-in flow requests online access and uses no refresh token. The browser’s own login cookies are controlled separately by that browser.

[Native OAuth best practices](https://www.rfc-editor.org/rfc/rfc8252.html) · [OAuth security best practices](https://www.rfc-editor.org/rfc/rfc9700.html) · [Microsoft authorization code flow](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow)

## Troubleshooting and verification

- If the system browser stays on a blank tab, check that localhost resolves to the local computer and that local security software allows the browser to reach the temporary port. A retry generates a new sign-in URL.
- If consent is refused, check the selected test user, allowed audiences and provider restrictions. If token exchange fails, check that the registration is for a desktop application and that the Google registration fields are paired correctly. A successful browser consent followed by a mailbox error can indicate an address mismatch, missing permission, or blocked IMAP or SMTP.
- From the repository root, run `cargo test --locked --manifest-path crates/signin/Cargo.toml`. Tests use synthetic accounts, local browser callbacks and simulated provider token responses. They check both providers, the code verifier, exact redirect, malformed callbacks, expiration and redacted errors.
- Live consent, provider approval and real mailbox access require a registered desktop application and a test mailbox. The offline checks exercise protocol behavior on this computer.
