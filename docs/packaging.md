# Building a MailWiz preview

MailWiz uses [BuildWiz 1.8.4](https://github.com/BatchRouter/BuildWiz/tree/v1.8.4). The workflow and the build scripts share one commit. Keep the application ID, Windows upgrade GUID and ExeWiz identity in [app.toml](../packaging/app.toml) stable across updates.

## Check the source

Run these commands from the MailWiz repository with Python 3.12+, Node, Rust and a checkout of the BuildWiz tag. In PowerShell, set `$env:BUILDWIZ` to the absolute path of that checkout's `scripts` directory. On Unix, use `export BUILDWIZ=/path/to/BuildWiz/scripts`. Use the Rust release pinned by BuildWiz for the host.

```sh
python3 -B scripts/pack-test.py
python3 -B scripts/pack-audit.py
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The first command simulates Windows dropping empty environment values between BuildWiz and the app’s Python helper. It checks the preview inventory, both download tables and the six native entry points using temporary archive fixtures. To exercise the Windows x64 package layout with [ExeWiz 0.5.6](https://github.com/BatchRouter/ExeWiz/releases/tag/v0.5.6) on the PATH, run the following command with a local Windows x64 build. It packs a temporary package, verifies it and extracts it without starting the app.

```powershell
python -B scripts/pack-test.py --windows-fixture target/release/mailwiz.exe
```

The release workflow runs the individual test suites of `crates/agenda`, `crates/delivery`, `crates/signin` and `crates/reader` with their lockfiles. It verifies the SHA-256 of the bundled WebAssembly module, exercises its imports, exports and message tests, builds the decoder again from its source and runs the same ABI checks against that build. The host tests also run against the rebuilt decoder using the debug-only `MAILWIZ_READER_WASM` override. The pinned release binary always embeds the checked-in module. These checks cover behavior on the test inputs. Reproducible byte-for-byte builds across different host toolchains require a separate comparison.

The guest build uses Rust 1.100.1, the separate guest lockfile and the following remapping flags to keep local home paths out of public packages. Set these flags for the WebAssembly command alone. See the [CI recipe](../.github/workflows/build.yml) for the complete check.

```bash
rustup toolchain install 1.100.1 --profile minimal --target wasm32-unknown-unknown
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s\037%s' \
  "--remap-path-prefix=$PWD=/mailwiz" \
  "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  "--remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/rustup")" \
  cargo +1.100.1 build --locked --release --manifest-path crates/reader/Cargo.toml --target wasm32-unknown-unknown --target-dir target/reader-ci
node crates/reader/tests/abi.mjs target/reader-ci/wasm32-unknown-unknown/release/mailwiz_reader.wasm
```

## Verify the packages

BuildWiz runs native tests on Linux, Windows and macOS and creates native packages on each supported CPU. Run installation tests only on disposable machines. The jobs install and remove software and may update system packages. Linux builds link OpenSSL 3 through native TLS. Portable Linux users need the distribution’s OpenSSL 3 runtime, CA certificates and a desktop session. The release executable must print `mailwiz 0.2.3` for `--version` and exit successfully for `--self-check`. The desktop opens with the title MailWiz.

The custom build commands in [pack.py](../scripts/pack.py) call the pinned BuildWiz packaging, window and installation checks. Before reading feature flags, the helper restores any missing empty settings from BuildWiz’s generated application environment. It preserves explicit feature selections. Its notice step merges the locked native and embedded WebAssembly dependencies, including a separate Rust 1.100.1 guest attribution. The in-tree agenda, delivery and sign-in crates share the root Apache-2.0 license. An unexpected local dependency stops the build. Cargo registry packages and the pinned CoreWiz and DesignWiz libraries go through the standard notice checks. [Supplemental texts](../packaging/third-party/sources.json) come from the revisions in Cargo's source archives for wasmi and wasm-tools. Recheck both the native and guest lockfiles when dependencies change. The Mac icon can be regenerated with `python3 scripts/pack-icons.py` and Pillow.

### Checking 0.2.3 changes

Use only synthetic preference text. Run `cargo test --locked thunderbird::` and verify that explicit authentication settings after comments and other preferences are included in account review. A mixed OAuth and password setup must remain unavailable. Unclosed comments must produce an error.

### Checking 0.2.2 changes

Run `cargo test --locked startup_tests`, `cargo test --locked account_import::`, `cargo test --locked thunderbird::` and `cargo test --locked file_requests_leave` with isolated temporary storage. The UI tests feed local settings from a synthetic folder. Verify a busy task and a pending send both survive a drop, Cancel remains available and an imported address stays disconnected through a restart. In the empty live preview, check the welcome screen and both profile selection buttons in English and Swedish. Check the existing Linux and macOS passphrase and temporary-session fixtures.

### Checking 0.1.1 regressions

Run the notice audit from the repository root with BUILDWIZ pointing at the pinned scripts. The audit derives the app identity and allowed Git dependencies from the manifest. Run the synthetic tests in each crate and use `cargo test --locked -- --include-ignored --nocapture` at the root for the search timing sample as well. Test the narrow inbox, open-file control, filter reset and a long Unicode paragraph in the disposable demo. Use the submission tests to check interrupted and accepted requests without contacting a real provider.

### Checking 0.2.1 changes

Run `cargo test --locked submission::tests::slow_save` with the synthetic clock fixtures. A save longer than the ordinary undo interval must leave that whole interval available. For a scheduled message the original target must stay fixed. A save that leaves less than the selected interval or five seconds, whichever is longer, must return to the editable draft. Test the Compose countdown in the demo. No live mailbox is required.

### Checking 0.2.0 changes

Use only synthetic messages and offline IMAP transcripts. Check the original and updated WebAssembly modules against the ABI test. Include changed mailbox generations, a deleted page cursor, stale message revisions, ambiguous server responses and lost write acknowledgements. Inspect short and wide windows with the command palette, a newsletter, an attachment, a calendar review and a delayed send. Exercise temporary storage and an authenticated profile with correct and incorrect passphrases on Linux and macOS. Check the old Windows profile fixture and migration of read and star flags.

Run the optional search samples with `cargo test --locked -- --ignored --nocapture --test-threads=1`. The million-message test generates 400 windows of 2,500 records each. It measures the query implementation against unique inputs and checks the result count. It does not open a million-message database. The mailbox limits still apply.

### Checking 0.1.5 changes

Run the root tests in a Windows desktop session with Credential Manager available. The vault fixtures use random MailWiz targets, short-lived test folders and synthetic values. Verify creation, replacement, lookup and deletion, an encrypted profile restart, explicit user confirmation, and the absence of the credential from serialized mailbox data. Test mismatch rejection before network access. The sign-in crate checks synthetic refresh, replacement, expiry and rejection against an in-process transport. Check unsupported platforms and temporary profiles for absence of saved-access actions. Use the independent locked crate tests and strict Clippy as above.

### Checking 0.1.4 changes

Use only synthetic address books, sample manifests and demo mail. Verify a sender can propose a contact but cannot modify the saved list. Check the recipient picker, favorites, duplicate addresses, draft protection and profile round trip. Review the compact and wide People screens, layout presets and account setup. Exercise the sign-in tests for Microsoft desktop manifests and run the account form tests both with and without synthetic compiled registrations. Never include a test registration in the release build.

### Checking 0.1.3 changes

The verification job now checks formatting and strict Clippy for all four independent component manifests. Run the native and WebAssembly reader tests for Reply-To, Cc and malformed headers. Inspect the synthetic compose and undo scenes at both window sizes. Run the draft recovery, profile protection, disabled renewal and credential rotation tests. Exercise cancellation, expiry, provider mismatch, stale file selection and attachment limits with synthetic inputs. Verify SMTP envelope recipients separately from the visible MIME headers. Use the invalid-endpoint fixture for failures before SMTP.

### Checking 0.1.2 changes

Use only synthetic fixtures. Verify the provider form in both languages and the rejection of a web client or unexpected service URL. Check ID replacement and removal through the profile tests. Import an invitation in the demo and cancel once before confirming. Use the timer tests to check the manual default, missed intervals and reset on failure. Review the date-order test with two time zones and missing dates.

## Preview checklist

1. Confirm `Cargo.toml`, the root lock and the release notes agree. Run `python3 "$BUILDWIZ/app.py" downloads` and use the exact output in README and the release notes. The preview uses version-specific links.
2. Run the workflow manually or on a pull request. Confirm all required and optional platform checks passed. The final job verifies all six target payloads with the SHA-256-pinned ExeWiz 0.5.6 kit. BuildWiz packages them into `MailWiz-Setup.ewz` and publishes 22 files including the checksum inventory and two install scripts.
3. Promote the reviewed source through dev and main. Only a tag matching the tested version on main can publish a preview. The release requires a successful workflow with exactly the same Git tree.
4. After publication, confirm the preview flag and tag commit. Download the files anonymously. Check each GitHub digest and verify the checksum manifest. Run `ewiz inspect MailWiz-Setup.ewz` and `ewiz test MailWiz-Setup.ewz --json` on those bytes. The preview includes no publisher signature. These checks verify integrity, package layout and extraction. Test actual mailbox access separately with a disposable account.

## Preview website

The Pages workflow uses BuildWiz and the matching DesignWiz website registration. Run the pinned BuildWiz `scripts/website.py` from the MailWiz checkout with `PRODUCT=MailWiz`, `CHECK=scripts/site.py`, the DesignWiz folder and a fresh output folder. Inspect the welcome image, download links, mobile layout and offline demo instructions. The site uses the published developer preview while a new tag is pending. Publishing checks that every linked file is present on a public prerelease. After a release, run Website on main and confirm the displayed tag, downloads and checksum file match the new preview.
