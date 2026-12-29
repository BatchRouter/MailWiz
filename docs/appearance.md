# MailWiz appearance

Open Settings with the gear or press Ctrl+, (Command+, on Mac). Changes take effect as you edit. Appearance preferences belong to MailWiz. Other Wiz apps keep their own settings.

For a quieter inbox, open **Inbox**, turn off **Sender initials** and **Message previews**, then use **Compact rows**. Return to regular rows to see initials and previews again. The folder sidebar and reading pane appear when the window has room. The list width setting takes effect when the reader sits beside the list.

## Everyday choices

- **Appearance** starts with **Follow Wiz**. It follows ShellWiz colours as they change. Choose Light or Dark for a separate MailWiz look. Light contrast and Dark contrast increase the contrast of labels and controls. Each local theme has a choice of Sky, Mint, Iris, Apricot or Gold accents, plus the default product colour.
- **Inbox** starts with the folder sidebar and reading pane visible. Turn off the reading pane to give the list more room. Choose compact rows, hide sender initials or turn off previews to fit more messages on screen. Enable Unread only to filter the list. Turn it off again to see previously read messages.
- **Reading** lets you try text size, line spacing and maximum text width on a sample message. These values apply to message text. Standard buttons and the settings panel keep their usual sizes.
- **Advanced** adjusts the message list width and the frames around settings cards. To set the frames locally, turn off Use theme default, then change Show borders. Follow Wiz uses the suite’s border preference by default. Local colour themes start with visible frames.
- **Reset appearance** restores the starting layout, typography, filters and Wiz colours while keeping the language selection. Mail and calendar data are separate from this reset.

In wider windows, press Ctrl+F (Command+F on Mac) and search for a page or option. For example, type `spacing` to open Reading. A narrow window puts page choices across the top. Use Tab to move through controls, Space to toggle options and the arrow keys to adjust focused sliders. Select the number next to a slider to enter a precise value.

## Defaults and ranges

MailWiz uses logical points so that text scales with the display.

| Setting | Default | Range |
| --- | ---: | ---: |
| Message list width | 310 | 230–510 |
| Message text size | 16 | 12–30 |
| Maximum text width | 700 | 320–1100 |
| Extra line spacing | 6 | 0–24 |

The default inbox shows all messages, previews and initials at regular density. English is the initial language. English and Swedish labels are available for the display controls. The shared Wiz settings search has English placeholder and empty-result text.

## Development checks

Call `Appearance::normalize` after loading preferences. Values outside the supported ranges are clamped, and non-finite numbers fall back to their defaults. Call `Appearance::apply` at startup and before painting the app. It updates the local context only when the chosen style changes. Pass a bounded area to `Appearance::show` so its pages can scroll independently.

Run `cargo test --locked appearance::tests` to check partial preference files, round trips, layout bounds, keyboard and pointer input, search and isolation between contexts. Open a temporary sample with `cargo run --locked -- --demo --settings`. For a persistence check, change the text size and contrast theme in a disposable profile, then reopen that profile. Check the original preferences in a second profile, then reset the first one.
