<p align="center"><img src=".github/wiz-mark.svg" width="96" height="96" alt=""></p>
<h1 align="center">MailWiz</h1>
<p align="center">Read mail from several accounts and plan your day in a local calendar.</p>

## Install

**Windows, macOS and Linux · 0.2.3 developer preview**

From a source checkout with [Rust and the desktop build tools](#build) installed, open PowerShell or a terminal and start an empty offline session.

```sh
cargo run --locked -- --demo
```

[Explore the MailWiz preview](https://batchrouter.github.io/MailWiz/) · [BatchRouter](https://batchrouter.com) develops MailWiz in Rust. The offline demo starts empty and discards changes on close. Keep your original messages and calendar files. For the first connection, use a test account. On macOS and Linux, create a [passphrase-protected profile](docs/storage.md) or work temporarily. Windows protects the saved profile using the current user’s Data Protection API (DPAPI). Sign in each session by default. Windows users can opt into [saved sign-in](docs/providers.md#remember-a-sign-in-on-windows) after connecting.

### Preview downloads

The [0.2.3 release page](https://github.com/BatchRouter/MailWiz/releases/tag/v0.2.3) is the publication point for the files below. Check the file against the release’s SHA256SUMS before opening it. The preview ships without publisher signing or Apple notarization. Your system may ask you to verify the source.

<a id="downloads"></a>

<details>
<summary>All platform downloads and installer options</summary>

| System | Installer | Without installing |
| --- | --- | --- |
| Every system, with [ExeWiz](https://github.com/BatchRouter/ExeWiz) | [MailWiz-Setup.ewz](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-Setup.ewz) |  |
| Windows x64 | [Setup](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-windows-x64-setup.exe) | [ZIP](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-windows-x64.zip) |
| Windows ARM64 | [Setup](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-windows-arm64-setup.exe) | [ZIP](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-windows-arm64.zip) |
| macOS 11 or later | [Disk image](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-macos-universal.dmg), [Package](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-macos-universal.pkg) | [Apple silicon](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-macos-apple-silicon.tar.gz), [Intel](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-macos-intel.tar.gz) |
| Linux x64 | [DEB](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-x64.deb), [RPM](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-x64.rpm) | [AppImage](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-x64.AppImage), [tar.gz](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-linux-x64.tar.gz) |
| Linux ARM64 | [DEB](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-arm64.deb), [RPM](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-arm64.rpm) | [AppImage](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/mailwiz-linux-arm64.AppImage), [tar.gz](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/MailWiz-linux-arm64.tar.gz) |

Also in the release: [install.sh](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/install.sh), [install.ps1](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/install.ps1), [SHA256SUMS](https://github.com/BatchRouter/MailWiz/releases/download/v0.2.3/SHA256SUMS).

</details>

To verify a portable download, open the folder containing it and run the matching command. Compare the full digest with the line for that exact filename in the published checksums.

| Terminal | Example for one processor |
| --- | --- |
| Windows x64 · PowerShell | `Get-FileHash .\MailWiz-windows-x64.zip -Algorithm SHA256` |
| Apple silicon · Terminal | `shasum -a 256 MailWiz-macos-apple-silicon.tar.gz` |
| Linux ARM64 · Terminal | `sha256sum MailWiz-linux-arm64.tar.gz` |

For a portable build, extract the archive and run `mailwiz.exe` on Windows or `./mailwiz` on Linux. On macOS, use the app bundle matching your processor. Pass `--demo` from a terminal for an empty offline session or `--self-check` for a local diagnostic.

[User guide](docs/guide.md) · [Sign-in](docs/providers.md) · [Calendar](docs/calendar.md) · [Reader](docs/reader.md) · [Preview notes](docs/releases/0.2.3.md) · [Report an issue](https://github.com/BatchRouter/MailWiz/issues)

![An empty MailWiz inbox with Add account, Import from Thunderbird and Open a message or mailbox](assets/inbox.png)

## Quick start

1. Start MailWiz normally. Choose **Add account** or **Import from Thunderbird**. For a saved file, choose **Open a message or mailbox**.
2. To [copy Thunderbird settings](docs/guide.md#import-from-thunderbird), choose **Find profiles** or **Choose folder…**. Select a local profile. Verify the addresses, server names and TLS ports. Check the accounts you want, then choose **Import selected**.
3. Choose **Connect** for each new account to review its settings and sign in. Imported accounts start disconnected. MailWiz copies settings only. Your Thunderbird passwords, messages, contacts and calendars stay in place.
4. To explore locally, run **mailwiz --demo** and open a disposable file. This session starts empty. Existing saved profiles keep their data.

Earlier feature screenshots in the linked guides use synthetic test fixtures. A fresh session opens with an empty inbox.

## Features

- **Read offline.** Open `.eml`, Apple Mail `.emlx` and mboxrd files up to 4 MiB each. MailWiz decodes common MIME parts, text encodings and HTML-only messages. HTML-only messages use native text styling. Remote images stay blocked. Convert Outlook PST, OST and MSG files to individual MIME messages before importing. [Format guide](docs/reader.md)
- **Find a conversation.** Search across accounts with `from:`, `subject:`, `is:unread`, `is:starred` and `has:attachment`. Combine terms or prefix one with `-` to exclude it. Try `is:unread -has:attachment`.
- **Connect accounts.** Type your address for a provider suggestion. Check up to 25 recent Inbox entries per account over TLS, manually or at a chosen interval. Load older inbox pages and explicitly update a server read or star flag. Filing stays local. Review plain or formatted messages before sending via SMTP. [Recover an interrupted send](docs/guide.md#if-sending-stops). Google and Microsoft browser sign-in require a registered desktop application and provider permission in this preview. Import a Google Desktop JSON file or a Microsoft Entra manifest, or enter a public client ID. Reconnect remembers the ID after a successful sign-in. Choose session renewal for a long workday. Windows users can separately confirm **Remember on this PC** to reconnect later from Accounts. [Provider setup](docs/providers.md) · [Mail transport](docs/delivery.md)
- **Review a reply.** Check Reply-To and Cc in the reader. Review recipients and any files you attach. Cancel within ten seconds by default with **Undo send** or **Esc**. Change the delay under **Sending options**.
- **Keep a local address book.** Open [People](docs/people.md) to add contacts, mark favorites or write to someone. Start typing a saved name in To, Cc or Bcc and check the full email address before choosing it.
- **Plan your day.** Select a date in the full-window calendar to see events and tasks. Review [calendar files](docs/calendar-files.md) or refresh a [Google or Outlook calendar](docs/calendar-sync.md) with separate read-only sign-in. [Calendar guide](docs/calendar.md)
- **Make room for reading.** Try Standard, Focus, Compact or Large text. Choose English or Swedish for the main controls, adjust text size and paragraph spacing, or hide the reading pane for a wider message list. [Appearance](docs/appearance.md)

## Everyday tools

- Press **Ctrl+K** or **Command+K** for [commands and shortcuts](docs/commands.md).
- [Find a conversation](docs/organization.md), set follow-up reminders or assign labels automatically. [Read in a separate window](docs/reading-tools.md).
- [Review a formatted reply](docs/compose.md), schedule it for later in this session or add a per-account signature.
- [Check an older page or update an inbox flag](docs/imap.md). [Plan recurring events and tasks](docs/calendar.md).

## Research and benchmarks

How much of a message does the reader need to display? Three sample messages cover an HTML email with a test tracking pixel, a text attachment and a calendar invitation. Run `mailwiz --self-check` to check text extraction, attachment listing and event decoding. These checks use synthetic messages and require no mailbox credentials. The [research notes](docs/research.md) set out the workloads and targets for future performance measurements.

MailWiz runs the mail decoder in a fresh WebAssembly instance with no imported host functions. The host limits input, output, memory, stack depth and the work each decode can consume. The reader shows text and attachment details. It skips scripts and remote images and keeps attachment files closed. Calendar import uses a separate native parser for a limited set of fields.

Isolation reduces exposure to malicious messages. It cannot verify a sender, detect every virus or protect a file opened in another program. A message can still contain a convincing scam. Check requests for payments and sign-ins through a trusted channel. Review the [security research](docs/research.md), [decoder checks](docs/reader.md) and [calendar import policy](docs/calendar.md) for what the preview covers.

<a id="build"></a>

## Build from source

Use Git, stable Rust with Cargo, rustfmt and Clippy. The desktop CI toolchain is Rust 1.101.0. CI rebuilds and tests the WebAssembly reader with Rust 1.100.1 and Node.js. Windows requires the Visual Studio C++ Build Tools and Windows SDK for an MSVC build. Install Xcode Command Line Tools on macOS. On Ubuntu, install `build-essential`, `pkg-config`, `libssl-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxi-dev`, `libxrandr-dev`, `libegl1-mesa-dev` and `libgl1-mesa-dev`.

```sh
git clone https://github.com/BatchRouter/MailWiz.git
cd MailWiz
cargo build --locked --release
cargo run --locked -- --self-check
cargo run --locked -- --demo
```

The desktop build checks the bundled decoder against its recorded SHA-256 digest. Follow the [reader build instructions](docs/reader.md) when changing it. The executable is `target/release/mailwiz.exe` on Windows and `target/release/mailwiz` on Linux and macOS.

### Verify a change

Run these checks from the repository root with synthetic messages.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path crates/agenda/Cargo.toml
cargo test --locked --manifest-path crates/delivery/Cargo.toml
cargo test --locked --manifest-path crates/reader/Cargo.toml
cargo test --locked --manifest-path crates/signin/Cargo.toml
```

### Live development

Check out [CoreWiz](https://github.com/BatchRouter/CoreWiz) alongside MailWiz. Start the watcher from the MailWiz directory with Python 3.10 or later. Keep it in an empty session and close any other watcher for this checkout first. A rebuild can close the old window while you are typing.

**PowerShell**

```powershell
$env:MAILWIZ_DEMO = '1'
python ../CoreWiz/scripts/live.py MailWiz --from .. --folder .
Remove-Item Env:MAILWIZ_DEMO
```

**macOS and Linux · Terminal**

```sh
MAILWIZ_DEMO=1 python3 ../CoreWiz/scripts/live.py MailWiz --from .. --folder .
```

Save an edit in `src/`, wait for the rebuild and verify the empty inbox in the reopened window. Close the preview to stop the watcher. [CoreWiz live guide](https://github.com/BatchRouter/CoreWiz/blob/dev/AI/instructions/live.md)

## The Wiz family

[BatchRouter](https://batchrouter.com) makes MailWiz and the other [Wiz tools](https://batchrouter.github.io/StartWiz/). [DesignWiz](https://github.com/BatchRouter/DesignWiz) supplies the shared controls and themes. [CoreWiz](https://github.com/BatchRouter/CoreWiz) handles application folders and live development. [BuildWiz](https://github.com/BatchRouter/BuildWiz) defines the desktop packages for six targets. [ExeWiz](https://github.com/BatchRouter/ExeWiz) opens the universal installer.

## License

[Apache License 2.0](LICENSE) · [Copyright and attribution](NOTICE). Package builds include third-party notices for the app and the embedded message reader.
