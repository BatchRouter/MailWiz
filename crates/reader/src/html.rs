//! HTML is a source of text. This module has no browser, image loader or CSS engine.
use super::{MAX_OUTPUT, Result, visible};
use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};
use serde::Serialize;

const MAX_LEVELS: usize = 96;
const MAX_TOKENS: usize = 120_000;
const MAX_STYLES: usize = 1024;
const MAX_LINKS: usize = 64;

#[derive(Debug, Serialize)]
pub(super) struct Block {
    start: usize,
    end: usize,
    style: Style,
}

#[derive(Debug, Serialize)]
pub(super) struct Link {
    label: usize,
    start: usize,
    end: usize,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Style {
    Heading,
    Subheading,
    Quote,
    Code,
    Strong,
    Emphasis,
    Destination,
    Cell,
}

fn style(name: &[u8]) -> Option<Style> {
    Some(match name {
        b"h1" => Style::Heading,
        b"h2" | b"h3" | b"h4" | b"h5" | b"h6" => Style::Subheading,
        b"blockquote" => Style::Quote,
        b"pre" | b"code" | b"kbd" | b"samp" => Style::Code,
        b"strong" | b"b" | b"th" => Style::Strong,
        b"i" | b"em" | b"cite" => Style::Emphasis,
        b"td" => Style::Cell,
        _ => return None,
    })
}

fn block(name: &[u8]) -> bool {
    matches!(
        name,
        b"address"
            | b"article"
            | b"aside"
            | b"blockquote"
            | b"div"
            | b"footer"
            | b"h1"
            | b"h2"
            | b"h3"
            | b"h4"
            | b"h5"
            | b"h6"
            | b"header"
            | b"li"
            | b"main"
            | b"ol"
            | b"p"
            | b"pre"
            | b"section"
            | b"table"
            | b"tr"
            | b"ul"
    )
}

fn void(name: &[u8]) -> bool {
    matches!(
        name,
        b"area"
            | b"base"
            | b"br"
            | b"col"
            | b"embed"
            | b"hr"
            | b"img"
            | b"input"
            | b"link"
            | b"meta"
            | b"param"
            | b"source"
            | b"track"
            | b"wbr"
    )
}

fn attr<'a>(tag: &'a StartTag<()>, key: &[u8]) -> &'a str {
    tag.attributes
        .get(key)
        .and_then(|v| std::str::from_utf8(&v.value).ok())
        .unwrap_or_default()
}

fn hidden(tag: &StartTag<()>) -> bool {
    if matches!(
        tag.name.as_slice(),
        b"head"
            | b"title"
            | b"script"
            | b"style"
            | b"template"
            | b"iframe"
            | b"noscript"
            | b"object"
            | b"audio"
            | b"video"
            | b"svg"
            | b"math"
            | b"canvas"
            | b"button"
            | b"textarea"
            | b"select"
    ) || tag.attributes.contains_key(b"hidden".as_slice())
        || attr(tag, b"aria-hidden")
            .trim()
            .eq_ignore_ascii_case("true")
    {
        return true;
    }
    attr(tag, b"style").split(';').any(|kv| {
        let Some((key, value)) = kv.split_once(':') else {
            return false;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value
            .split('!')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        matches!(
            (key.as_str(), value.as_str()),
            ("display", "none")
                | ("visibility", "hidden" | "collapse")
                | ("opacity" | "font-size", "0" | "0px")
                | ("mso-hide", "all")
        )
    })
}

fn link(value: &str) -> String {
    let target = value.trim();
    let allowed = ["https://", "http://", "mailto:"].iter().any(|prefix| {
        target
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    });
    let user_info = target.split_once("://").is_some_and(|(_, rest)| {
        rest.split(['/', '?', '#'])
            .next()
            .is_some_and(|s| s.contains('@'))
    });
    if allowed
        && !user_info
        && !target.contains('\\')
        && target.len() <= 2048
        && target.chars().all(|c| visible(c) && !c.is_whitespace())
    {
        format!(" [{target}]")
    } else {
        " [link omitted]".into()
    }
}

#[derive(Default)]
struct Preview {
    text: String,
    space: bool,
    destination: Option<(usize, String)>,
    pre: bool,
    blocks: Vec<Block>,
    links: Vec<Link>,
    styles: Vec<Style>,
    run: usize,
}

impl Preview {
    fn finish_run(&mut self) {
        let end = self.text.len();
        if self.run < end
            && self.blocks.len() < MAX_STYLES
            && let Some(&style) = self.styles.last()
        {
            self.blocks.push(Block {
                start: self.run,
                end,
                style,
            });
        }
        self.run = end;
    }

    fn newline(&mut self, paragraph: bool) {
        self.space = false;
        if self.text.is_empty() {
            return;
        }
        if !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        if paragraph && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
    }

    fn finish_link(&mut self) {
        if let Some((label, target)) = self.destination.take() {
            self.finish_run();
            let start = self.text.len() + 2;
            self.text.push_str(&target);
            let end = self.text.len() - 1;
            if self.blocks.len() < MAX_STYLES {
                self.blocks.push(Block {
                    start,
                    end,
                    style: Style::Destination,
                });
            }
            if self.links.len() < MAX_LINKS {
                self.links.push(Link { label, start, end });
            }
            self.run = self.text.len();
        }
    }

    fn words(&mut self, content: &[u8]) {
        for c in String::from_utf8_lossy(content).chars() {
            if !self.pre && c.is_ascii_whitespace() {
                self.space = !self.text.is_empty() && !self.text.ends_with('\n');
            } else if visible(c) || (self.pre && matches!(c, '\n' | '\t')) {
                if self.space {
                    self.text.push(' ');
                }
                self.space = false;
                self.text.push(c);
            }
        }
    }

    fn start(&mut self, tag: &StartTag<()>) {
        let name = tag.name.as_slice();
        if block(name) {
            self.newline(matches!(name, b"p" | b"blockquote" | b"h1" | b"h2" | b"h3"));
        }
        if let Some(kind) = style(name)
            && self.styles.len() < MAX_LEVELS
        {
            self.finish_run();
            self.styles.push(kind);
        }
        match name {
            b"pre" => self.pre = true,
            b"br" | b"hr" => self.newline(false),
            b"li" => self.text.push_str("• "),
            b"td" | b"th" if !self.text.is_empty() && !self.text.ends_with('\n') => {
                self.text.push_str("  ");
                self.space = false;
            }
            b"a" => {
                self.finish_link();
                let href = attr(tag, b"href");
                if !href.is_empty() {
                    self.destination = Some((self.text.len(), link(href)));
                }
            }
            // Small tracking pixels with empty or deceptive alt text add no useful content.
            b"img"
                if !matches!(attr(tag, b"width"), "0" | "1")
                    && !matches!(attr(tag, b"height"), "0" | "1") =>
            {
                let alt = super::line(attr(tag, b"alt"), 160);
                if !alt.is_empty() {
                    self.words(format!("[Image: {alt}]").as_bytes());
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &[u8]) {
        if name == b"a" {
            self.finish_link();
        }
        if name == b"pre" {
            self.pre = false;
        }
        if let Some(kind) = style(name)
            && let Some(i) = self.styles.iter().rposition(|&s| s == kind)
        {
            self.finish_run();
            self.styles.truncate(i);
        }
        if block(name) {
            self.newline(name == b"p");
        }
    }
}

pub(super) fn extract(raw: &str, letter: &mut super::Letter) -> Result<()> {
    let mut emitter = DefaultEmitter::<()>::new_with_span();
    emitter.naively_switch_states(true);
    let mut preview = Preview::default();
    let mut suppressed: Vec<html5gum::HtmlString> = Vec::new();
    for (i, token) in Tokenizer::new_with_emitter(raw, emitter).enumerate() {
        if i >= MAX_TOKENS || preview.text.len() > MAX_OUTPUT {
            return Err("The HTML message exceeds the preview limits.");
        }
        match token.map_err(|_| "Unable to read this HTML message.")? {
            Token::StartTag(tag) => {
                if !suppressed.is_empty() || hidden(&tag) {
                    // A trailing slash does not close an ordinary HTML element.
                    // Keep its text suppressed until the corresponding end tag.
                    if !void(&tag.name) {
                        if suppressed.len() == MAX_LEVELS {
                            return Err("HTML nesting exceeds the preview limit.");
                        }
                        suppressed.push(tag.name);
                    }
                } else {
                    preview.start(&tag);
                }
            }
            Token::EndTag(tag) => {
                if suppressed.is_empty() {
                    preview.end(&tag.name);
                } else if let Some(i) = suppressed.iter().rposition(|name| name == &tag.name) {
                    suppressed.truncate(i);
                }
            }
            Token::String(text) if suppressed.is_empty() => preview.words(&text.value),
            _ => {}
        }
    }
    preview.finish_link();
    preview.finish_run();
    let text = preview.text.trim();
    if text.is_empty() {
        return Ok(());
    }
    if !letter.body.is_empty() {
        letter.body.push_str("\n\n");
    }
    let offset = letter.body.len();
    if offset + text.len() > MAX_OUTPUT {
        return Err("The decoded message is too large to display.");
    }
    let left = preview.text.len() - preview.text.trim_start().len();
    // Apply offsets after trimming and joining alternatives, preserving the
    // text projection used by search, replies and previous mailbox versions.
    let shift = |n: usize| offset + n.saturating_sub(left).min(text.len());
    for mut block in preview.blocks {
        if letter.blocks.len() == MAX_STYLES {
            break;
        }
        block.start = shift(block.start);
        block.end = shift(block.end);
        if block.start < block.end {
            letter.blocks.push(block);
        }
    }
    for link in preview
        .links
        .into_iter()
        .take(MAX_LINKS - letter.links.len())
    {
        letter.links.push(Link {
            label: shift(link.label),
            start: shift(link.start),
            end: shift(link.end),
        });
    }
    letter.body.push_str(text);
    Ok(())
}
