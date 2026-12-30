# MailWiz 0.2.3 feature inventory

These are the controls and behaviors present in the preview. [Research candidates](research.md) include additional ideas that have not shipped. Run `mailwiz --demo` for an empty session. The [Thunderbird importer](guide.md#import-from-thunderbird) lets a saved profile review local IMAP and SMTP settings before saving disconnected accounts. Sign-in and submission are disabled in demo mode.

| Area | Five things to try |
| --- | --- |
| Accounts | 1. Add multiple accounts. 2. Open the unified inbox. 3. Filter to an account. 4. Sign out while retaining local mail. 5. Forget a server profile. |
| Connection | 6. Get a local provider suggestion or choose from five presets. 7. Configure a custom TLS host. 8. Use a provider app password. 9. Use browser OAuth with a registered Google or Microsoft desktop client. 10. Refresh up to 25 recent Inbox entries manually or on a timer without setting the server read flag. |
| Files | 11. Open EML. 12. Read Apple EMLX. 13. Import an mbox batch. 14. Drop a file on the window. 15. Open a file by command line. |
| Reading | 16. Prefer plain MIME text. 17. Read HTML as static text. 18. Inspect attachment metadata. 19. Find a phrase in the displayed text. 20. Copy a message or its sender. |
| Organizing | 21. Toggle read state. 22. Star a message. 23. Snooze for a day. 24. Archive and restore. 25. Move a local copy to trash and recover it. |
| Search | 26. Search sender, To and subject. 27. Exclude terms. 28. Filter by date range. 29. Assign and search a label. 30. Reuse saved query text in All mail for the selected account scope. |
| Filters | 31. Show unread only. 32. Find invitations. 33. Show attachments only. 34. Sort by message date, newest or oldest first. 35. Search archived and current mail together. |
| Writing | 36. Reopen the current draft. 37. Reply with a short quotation. 38. Forward short messages as text. 39. Choose a sending identity and enter To, Cc and Bcc recipients. 40. Edit and insert a signature. |
| Calendar | 41. Browse months. 42. Add local events. 43. Review an invitation before adding it. 44. Export a calendar. 45. Remove events. |
| Appearance | 46. Choose a theme and accent. 47. Switch between English and Swedish. 48. Change row density and preview text. 49. Toggle the sidebar and reading pane. 50. Adjust text size, reader width and paragraph spacing. |
| Delivery | 51. Review Reply-To and received Cc. 52. Attach file snapshots and check names and sizes. 53. Cancel before SMTP with Undo send. 54. Choose a delay or send immediately after review. 55. Opt in to browser access renewal during a session and optionally remember eligible sign-ins on Windows. |
| People and setup | 56. Save and edit local contacts. 57. Search and favorite contacts. 58. Select a saved address when writing to someone. 59. Load an Entra desktop manifest. 60. Switch between four reading layouts. |
| Inbox updates | 61. Load older mail in pages. 62. Reconcile fetched flags. 63. Explicitly change a server read flag. 64. Change a server star. 65. Signal new mail in the taskbar or Dock during timed checks. |
| Organization | 66. Search exact phrases. 67. Combine alternatives with OR. 68. Group related messages. 69. Add follow-up reminders. 70. Label new mail with local rules. |
| Reading | 71. View native HTML text styles. 72. Inspect link destinations. 73. Preview small plain-text files. 74. Detach a message into another window. 75. Read local sentence highlights. |
| Productivity | 76. Find actions in the command palette. 77. Customize shortcuts. 78. Add a sender-specific signature. 79. Format a message with a plain fallback. 80. Schedule a reviewed send for this session. |
| Planning and privacy | 81. Create recurring events. 82. Review supported finite series. 83. Track local tasks. 84. Lock a Linux or macOS mailbox with a passphrase. 85. Choose a temporary session instead. |
| Calendar connections | 86. Review iCalendar and simple vCalendar files. 87. Import compatible CSV or TSV schedules. 88. Fetch Google primary events. 89. Fetch Outlook calendar occurrences. 90. Review changes and remove synced copies by account. |

Calendar connections require a [separate registered client and consent](calendar-sync.md). The [account guide](providers.md) explains Google Desktop JSON import and reconnecting with a remembered public client ID. The [user guide](guide.md) covers the inbox timer, search scope, draft and quotation limits.

The reader runs in a capability-free WebAssembly guest. Small text attachments can have inert previews. No original MIME archive, live tracking images, two-way folder synchronization or remote calendar editing is provided. Windows uses DPAPI. Linux and macOS offer a passphrase-protected profile. See [the guide](guide.md) for precise limits.
