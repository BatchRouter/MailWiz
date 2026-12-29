# MailWiz appearance

Open Settings with the gear or press Ctrl+, (Command+, on Mac). Changes take effect as you edit. Appearance preferences belong to MailWiz. Other Wiz apps keep their own settings.

**Compact rows** hides initials and previews in the list. Return to regular rows to use the **Sender initials** and **Message previews** options again. The folder sidebar and reading pane appear when the window has room. The list width setting takes effect when the reader sits beside the list.

## Pick a layout

In this preview, open **Appearance** and choose a **Layout preset**. The layout changes immediately. You can try another preset at any time.

| Preset | What you see |
| --- | --- |
| **Standard** | Regular rows with initials and previews, a folder sidebar and a reading pane when space permits. Messages use 16 pt text. |
| **Focus** | A full-width inbox. Open a message to read it on its own, use **Back** to return and **Folders** to switch folders. |
| **Compact** | Short rows with sender and subject. Initials and previews are hidden. |
| **Large text** | Standard inbox with 22 pt message text and 14 pt paragraph spacing. |

Each choice starts from the standard inbox and reading dimensions. Your language, colours, borders and unread filter stay as you set them. Select **Standard** to restore the starting layout and keep those preferences.

Fine-tune a preset using **Inbox**, **Reading** and **Advanced**. **Custom layout** appears when the controls differ from all four presets. Existing profiles keep their current values when you upgrade.

## Everyday choices

- **Appearance** starts with **Follow Wiz**. It follows ShellWiz colours as they change. Choose Light or Dark for a separate MailWiz look. Light contrast and Dark contrast increase the contrast of labels and controls. Each local theme has a choice of Sky, Mint, Iris, Apricot or Gold accents, plus the default product colour.
- **Inbox** starts with the folder sidebar and reading pane visible. Turn off the reading pane to give the list more room. Choose compact rows, hide sender initials or turn off previews to fit more messages on screen. Enable Unread only to filter the list. Turn it off again to see previously read messages.
- **Reading** lets you try text size, paragraph spacing and maximum text width on a sample message. These values apply to message text. Standard buttons and the settings panel keep their usual sizes.
- **Advanced** adjusts the message list width and the frames around settings cards. To set the frames locally, turn off Use theme default, then change Show borders. Follow Wiz uses the suite’s border preference by default. Local colour themes start with visible frames.
- **Reset appearance** restores the starting layout, typography, filters and Wiz colours while keeping the language selection. Mail and calendar data are separate from this reset.

In wider windows, press Ctrl+F (Command+F on Mac) and search for a page or option. For example, type `spacing` to open Reading. A narrow window puts page choices across the top. Use Tab to move through controls, Space to toggle options and the arrow keys to adjust focused sliders. Select the number next to a slider to enter a precise value.

## Finding and reading mail in the preview

Use **Folders** when the sidebar is hidden. **All accounts** returns from an individual account or **On this device** to the combined inbox. The Open button in the header is available in both compact and wide windows.

When no control has keyboard focus, use **Up** and **Down** to move through the message list or **Home** and **End** to jump to either end. Selection follows your current filter and sort order. Press **Enter** to open the selection and mark it read. In a narrow window, press **Esc** to return to the list.

The filter icon next to **Check inbox** opens **Unread only**, **With attachments** and **Oldest first**. Type a search or apply a filter to see the match count. **Clear filters** clears the search and attachment filter, turns off the saved unread preference and restores newest first. The current folder and account stay selected. Opening an unread message marks it read and keeps it available in the reader while the unread list updates. Use Back in a narrow window to return to the list.

Messages appear newest first across accounts and imported files. Choose **Oldest first** to reverse the date order while keeping the open message selected. MailWiz compares timestamps across time zones. Messages with equal timestamps keep their mailbox order. Missing or invalid dates appear last in either direction.

**Save search** stores the text in the search box. Choose the account you want to search, then select a saved search in the sidebar. It opens **All mail** for that account, including archived messages and excluding Trash. Choose **All accounts** first to search across accounts. **Unread only** still applies. The attachment filter clears when you open a saved search and the current sort order stays in effect.

Choose **More** and **Find in message** to focus the search field. The count covers the displayed text. For long messages, the reader displays up to 128,000 UTF-8 bytes and 2,048 paragraphs. **Copy message** copies the entire text.

If MailWiz cannot open the profile, the status bar warns that changes disappear on close. Current operations and results appear below that warning.

## Defaults and ranges

MailWiz uses logical points so that text scales with the display.

| Setting | Default | Range |
| --- | ---: | ---: |
| Message list width | 310 | 230–510 |
| Message text size | 16 | 12–30 |
| Maximum text width | 700 | 320–1100 |
| Extra paragraph spacing | 10 | 0–24 |

The 0.1.1 default adds more space between paragraphs. Existing profiles keep their saved spacing. The default inbox shows all messages, previews and initials at regular density. English is the initial language. English and Swedish labels are available for the display controls. The shared Wiz settings search has English placeholder and empty-result text.

## Development checks

Call `Appearance::normalize` after loading preferences. Values outside the supported ranges are clamped, and non-finite numbers fall back to their defaults. Call `Appearance::apply` at startup and before painting the app. It updates the local context only when the chosen style changes. Pass a bounded area to `Appearance::show` so its pages can scroll independently.

Run `cargo test --locked appearance::tests` to check partial preference files, preset changes and round trips, layout bounds, keyboard and pointer input, search and isolation between contexts. Open a temporary sample with `cargo run --locked -- --demo --settings`. For a persistence check, change the text size and contrast theme in a disposable profile, then reopen that profile. Check the original preferences in a second profile, then reset the first one.
