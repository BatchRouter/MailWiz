# Read a Google or Outlook calendar

Open **Calendar → Sync** to bring upcoming events into MailWiz. This is a manual, one-way refresh of the primary calendar, from 30 days ago through 90 days ahead. You can try the calendar layout with `mailwiz --demo --calendar`. Live sign-in is disabled in the demo.

## Connect

1. Choose Google or Outlook and enter your full email address. Use the same identity in your browser. Calendar access is independent of mail sign-in and mail app passwords.
2. In the public preview, load your Google Desktop JSON file or an Entra desktop manifest. For Microsoft you can also paste the application ID. See [desktop registration](providers.md) for the application type and redirect setup. The preview does not include publisher registrations.
3. Choose **Continue in browser**. Review the provider, account and permissions on its own site. If your organization manages consent, its administrator may need to approve the application.
4. Check the returned address, additions, updates and removal count. The list shows the incoming events. **Apply changes** replaces this account’s synced copies, including any that have been canceled or moved outside the date range. **Cancel** or close the review to keep the previous calendar. An empty replacement clears the linked copies.

## Refresh or remove

Choose **Sync** and the refresh icon next to an account to select its address again. Complete sign-in for each refresh. The grant is discarded after the request. To clear that account’s synced data on this device, choose the trash icon next to the account and confirm **Remove copies**. File imports, local events and other accounts stay in place. A calendar with no saved copies disappears from this list. Removing mail access is separate.

Only the provider can edit these events. Local edits, tasks, invitations and deletions are never uploaded. There is no background refresh, subscription, automatic RSVP or sync of secondary calendars. Exporting your calendar as an ICS file includes the synced copies, in readable text.

## Permissions and limits

- Google requires the Calendar API enabled for the project, a desktop OAuth client and consent for identity, verified email and the read-only owned-calendar event scope. MailWiz requests the primary calendar and expanded instances. [Google Calendar events](https://developers.google.com/workspace/calendar/api/v3/reference/events/list) · [Google identity](https://developers.google.com/identity/openid-connect/openid-connect)
- Microsoft uses delegated User.Read and Calendars.ReadBasic. The calendar view includes occurrences and exceptions. [Microsoft Graph calendar view](https://learn.microsoft.com/en-us/graph/api/calendar-list-calendarview?view=graph-rest-1.0) · [Account details](https://learn.microsoft.com/en-us/graph/api/user-get?view=graph-rest-1.0)
- MailWiz keeps the title, time span, optional location and a local identifier for each event. Timed entries use the device’s time zone. Unsupported dates, conflicting identities, invalid pages or too many events stop the refresh. You can keep using the previous copies. The calendar holds 1,024 entries total, including local tasks and file imports. A separate [file import](calendar-files.md) may duplicate events already in a cloud calendar.
- The provider adapters and review use synthetic test data. End-to-end consent and interoperability with live calendars still need validation. Back up the profile before upgrading. An older client can lose the connection metadata.
