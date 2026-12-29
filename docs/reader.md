# MailWiz reader

The app sends one message or mailbox to a disposable WebAssembly instance. The module has no imports. It receives the selected bytes and produces a text preview, attachment metadata and a calendar candidate. The host should bound memory, stack, execution fuel, input and output, validate the guest response, and discard the instance after every success, error or trap. An over-budget message can fail before the guest returns JSON. Never retry by parsing untrusted mail with the native test library.

## Reading a message

MailWiz prefers the plain MIME alternative. When only HTML is available, the reader uses your text size and theme to draw headings, emphasis, quotations, code, lists and table cells. Choose **Plain text** to turn off these styles for the open message. Search and Copy message use the same text in either view. Previously saved messages may show the earlier plain projection until they are imported again.

Expand **Review destinations** to inspect the first 64 HTML links locally. **Check suspicious links** highlights patterns such as a label showing a different website, an HTTP destination, numeric addresses, encoded international domains and addresses the preview cannot interpret. A warning can appear for a legitimate newsletter. A missing warning offers no assurance of authenticity. Compare the exact sender and reply address before responding. An unexpected Reply-To can route your answer to someone else. The reader performs no network lookup.

For eligible small plain text files, expand **Preview as text** under the filename. The app shows literal text in a selectable native label. Other file parts show their name, declared type and length. Some executable and macro-enabled filename extensions prompt a warning. A familiar name or declared type cannot establish what a file contains. This preview performs no virus scan.

## Reading policy

* Prefer the text alternative of a MIME message. Decode base64, quoted-printable, RFC 2047 encoded headers, MIME filename parameters and common legacy character sets. A single import accepts one RFC 5322 message (.eml), an Apple Mail message (.emlx) or an mboxrd mailbox beginning with a From separator. Apple Mail imports use the declared byte count and skip the following property list entirely. Truncated length-prefixed messages, PST/OST archive magic bytes and compound document signatures produce explicit errors. Each accepted message must contain at least one recognized header and a well-formed header block. Mailboxes use the qmail convention for quoted From lines. Split large archives before import. Other archive variants such as mboxcl with unquoted body separators can split incorrectly.
* Reduce HTML to inert Unicode text, preserving paragraphs, headings, lists, table separators, preformatted text, entities and image descriptions. A tokenizer extracts these details without a DOM, a JavaScript engine, CSS layout or a resource loader. Remote pixels, local file references and embedded media never load. Scripts, styles and common explicitly hidden content are suppressed. A trailing slash on a hidden HTML container keeps its contents suppressed through the closing tag. Malformed markup and CSS-only visibility rules can alter which words appear. Treat every displayed string as an unverified claim by the sender.
* A web or email link may show its literal destination beside its label. Unsafe or unsupported schemes receive an omission marker. Use a plain text label for this output. Avoid hyperlink detection, auto-navigation or trusting visible domains. Sender-controlled Unicode, redirects, deceptive labels and lookalike domains still require review.
* Each attachment is represented by its display name, declared MIME type and decoded size in bytes. Treat these values as untrusted metadata. The guest can return a sanitized Unicode preview of an explicitly declared text/plain file. The protected mailbox stores that preview with the message. File payloads stay inside the guest, with no automatic saving, launching or operating-system preview. The first recognized iCalendar part in the outer message can separately provide text for review. The 256 KiB limit applies both to transfer-decoded bytes and to the resulting UTF-8 text. Calendar data can contain untrusted controls, URLs and event instructions. Never fetch, subscribe, insert or reply automatically. The attachment list can include nested message files. Nested messages never contribute calendar actions.
* Header, address and filename display strings are bounded and directional overrides are removed. A sender's name, address, date and Message-ID provide display metadata. They cannot establish provenance, account ownership or sender authentication. Encrypted bodies require a separate decryption workflow. The reader performs no signature verification. Native proprietary archives such as PST, MSG and TNEF require external conversion to MIME mail for this preview.

### Native presentation

The HTML tokenizer emits ordered, non-overlapping UTF-8 byte ranges over the displayed body. The desktop checks boundaries before layout and chooses the fonts, colors and styles from its own palette. The guest can request only headings, emphasis, bold text, quotes, code, a table cell or the destination of an inactive link. Hidden or malformed styles can still influence which text appears. No webview runs in this path.

The optional fields below default to empty on older imports. All offsets are measured in bytes from the start of the final UTF-8 body, after trimming and joining MIME parts.

| Field | Contents and limits |
| --- | --- |
| `blocks` | Up to 1,024 style ranges with inclusive start, exclusive end and a fixed style name. Remaining words retain their normal body style. |
| `links` | Up to 64 annotations, each storing the label start and the destination start and end. The literal target appears in brackets after the label. Unsupported schemes, embedded web credentials, whitespace, backslashes, controls and targets over 2,048 bytes yield an omission marker. |
| `previews` | Up to eight plain text excerpts with a zero-based attachment index. Both the transfer-decoded and UTF-8 sizes must fit in 12 KiB each. The combined preview budget is 32 KiB per message. |
| `in_reply_to` and `references` | One unambiguous parent ID and up to 32 recent reference IDs. Each hint is limited to 512 printable ASCII bytes, with one @ and no surrounding brackets. Treat all hints as sender-controlled. |

## Interface

Build the isolated package from the MailWiz root. Keep its independent lockfile under version control. The desktop runtime needs the compiled module in its build process.

~~~sh
rustup target add wasm32-unknown-unknown
CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s\037%s' \
  "--remap-path-prefix=$PWD=/mailwiz" \
  "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  "--remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/rustup")" \
cargo build --manifest-path crates/reader/Cargo.toml --release --locked --target wasm32-unknown-unknown
cargo test --manifest-path crates/reader/Cargo.toml --locked
cargo clippy --manifest-path crates/reader/Cargo.toml --locked --all-targets -- -D warnings
node crates/reader/tests/abi.mjs crates/reader/target/wasm32-unknown-unknown/release/mailwiz_reader.wasm
~~~

When CARGO_TARGET_DIR is set, pass the path under that directory instead. The synthetic tests use reserved example addresses. Before updating the bundled module and SHA-256 digest, remap workspace, Cargo and Rustup paths as shown above. The Node smoke check verifies the absence of local source paths, zero host imports, an exact export list and the wire format against the built module.

The guest exports memory and two functions. Call allocate(len) once, write the raw bytes to the returned u32 pointer, then call decode(ptr, len) with that exact pair. It returns a u64 with the result pointer in bits 63 through 32 and length in bits 31 through 0. Read from the current memory after the call, accounting for growth. Zero means an invalid allocation or buffer. The result is a UTF-8 JSON string for a rejected import or an array of records on success.

~~~json
[{
  "subject":"Meeting", "from":"Ada <ada@example.test>", "to":"team@example.test",
  "from_addr":"ada@example.test", "reply_to":null, "cc":"Jo <jo@example.test>",
  "date":"1997-11-21T09:55:06-06:00", "body":"Please review.", "html":false,
  "attachments":[{"name":"report.pdf","mime":"application/pdf","size":615}],
  "calendar":"", "id":"a@example.test"
}]
~~~

The html flag means the preview came from HTML. Both paths yield text. Optional presentation ranges drive the native styling described above. The calendar field contains decoded iCalendar text or an empty string. Dates are RFC 3339 when parseable. The instance must be discarded after copying the response. The native rlib is available for tests only.

The display fields `from`, `to` and `cc` each show up to 32 mailboxes. Display text may be cleaned or shortened. Use the separate reply fields when preparing a draft. The guest accepts a single bare ASCII mailbox or one enclosed in angle brackets when the parsed address matches its original bytes exactly. The host must validate the candidate and let the user review it. All addresses remain unverified.

| Guest output | Meaning for Reply |
| --- | --- |
| `reply_to` contains a mailbox | Propose that mailbox. |
| `reply_to` is `null` | The header is absent. Check `from_addr`. |
| `reply_to` is an empty string | The header was present but unsuitable. Leave the recipient blank for manual entry. |
| `from_addr` is an empty string | The sender field was absent or unsuitable for automatic use. |

Duplicate fields, multiple mailboxes, groups, malformed syntax, invisible characters in addresses and addresses over 254 bytes require manual review. Unusual syntax such as comments or quoted local parts may also require manual entry. Review these cases with the synthetic fixtures in [import.rs](../crates/reader/tests/import.rs) and [abi.mjs](../crates/reader/tests/abi.mjs).

| Boundary | Limit |
| --- | ---: |
| Input | 4 MiB including the Apple Mail wrapper |
| Output including JSON escaping | 6 MiB |
| Records per import | 256 |
| MIME parts per message | 256 |
| MIME nesting and transfer-encoded nested messages | 16 and 3 |
| Header block, fields and parsed values | 128 KiB, 2048 and 4096 |
| Attachments per message | 128 |
| Calendar transfer-decoded bytes | 256 KiB |
| HTML tokens and hidden nesting | 120,000 and 96 |

## Standards and references

The guest uses the typed MIME, mbox and charset APIs in [mail-parser](https://github.com/stalwartlabs/mail-parser) and the tokenizer in [html5gum](https://github.com/untitaker/html5gum). The parser recovers some damaged messages. For multipart alternatives, legacy headers and file metadata, see [RFC 2046](https://www.rfc-editor.org/rfc/rfc2046), [RFC 2047](https://www.rfc-editor.org/rfc/rfc2047) and [RFC 2183](https://www.rfc-editor.org/rfc/rfc2183). Mailbox dialects and calendar conventions are described in [RFC 4155](https://www.rfc-editor.org/rfc/rfc4155) and [RFC 6047](https://www.rfc-editor.org/rfc/rfc6047). Remote resources can reveal message opens, timing and network information. [Thunderbird guidance](https://support.mozilla.org/en-US/kb/remote-content-in-messages)
