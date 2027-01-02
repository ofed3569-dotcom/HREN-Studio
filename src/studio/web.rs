// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Read bounded public text responses and explicitly published caption tracks.
//! No page scripts, media decoders, authentication or link crawling.
use anyhow::{Result, anyhow, ensure};
use html5ever::{
    tendril::StrTendril,
    tokenizer::{BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind},
};
use std::{
    cell::RefCell,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};
use url::{Host, Url};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_URL: usize = 4096;

#[derive(Debug)]
pub(super) struct WebDocument {
    pub name: String,
    pub text: String,
    pub origin: String,
}

fn public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !matches!(a, 0 | 10 | 127 | 224..=255)
        && !(a == 100 && (64..=127).contains(&b))
        && !(a == 169 && b == 254)
        && !(a == 172 && (16..=31).contains(&b))
        && !(a == 192 && (b == 168 || (b == 0 && matches!(c, 0 | 2)) || (b == 88 && c == 99)))
        && !(a == 198 && (matches!(b, 18 | 19) || (b == 51 && c == 100)))
        && !(a == 203 && b == 0 && c == 113)
}

fn public_v6(address: Ipv6Addr) -> bool {
    let [a, b, ..] = address.segments();
    // Restrict to global unicast and exclude transition/documentation ranges.
    (0x2000..=0x3fff).contains(&a)
        && a != 0x2002
        && a != 0x3fff
        && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
}

fn public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => public_v4(address),
        IpAddr::V6(address) => public_v6(address),
    }
}

fn validate_url(input: &str) -> Result<Url> {
    ensure!(
        !input.is_empty()
            && input.len() <= MAX_URL
            && !input
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\'),
        "web_url"
    );
    let mut url = Url::parse(input).map_err(|_| anyhow!("web_url"))?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none(),
        "web_url"
    );
    ensure!(
        url.port_or_known_default() == Some(if url.scheme() == "https" { 443 } else { 80 }),
        "web_url"
    );
    let allowed = match url.host().ok_or_else(|| anyhow!("web_url"))? {
        Host::Ipv4(address) => public_ip(address.into()),
        Host::Ipv6(address) => public_ip(address.into()),
        Host::Domain(domain) => {
            let domain = domain.trim_end_matches('.');
            domain.contains('.')
                && ![
                    ".localhost",
                    ".local",
                    ".internal",
                    ".lan",
                    ".home",
                    ".home.arpa",
                    ".onion",
                    ".invalid",
                    ".test",
                ]
                .iter()
                .any(|suffix| domain.ends_with(suffix))
        }
    };
    ensure!(allowed, "web_url");
    url.set_fragment(None);
    Ok(url)
}

fn follow_url(base: &Url, location: &str) -> Result<Url> {
    ensure!(
        !location.is_empty()
            && location.len() <= MAX_URL
            && !location
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\'),
        "web_url"
    );
    let resolved = base.join(location).map_err(|_| anyhow!("web_url"))?;
    let url = validate_url(resolved.as_str())?;
    ensure!(
        base.scheme() != "https" || url.scheme() == "https",
        "web_url"
    );
    Ok(url)
}

fn stored_origin(url: &Url) -> String {
    let mut clean = url.clone();
    clean.set_query(None);
    clean.set_fragment(None);
    clean.to_string()
}

fn text_lines(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .lines()
        .map(|line| {
            line.chars()
                .filter(|c| !c.is_control() || c.is_whitespace())
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Default)]
struct HtmlContent {
    title: String,
    text: String,
    tracks: Vec<(String, bool)>,
    excluded: Vec<String>,
    title_open: bool,
    video_depth: usize,
    overflow: bool,
}

impl HtmlContent {
    fn append(&mut self, text: &str) {
        let output = if self.title_open {
            &mut self.title
        } else if self.excluded.is_empty() {
            &mut self.text
        } else {
            return;
        };
        if output.len().saturating_add(text.len()) > MAX_BYTES {
            self.overflow = true;
        } else {
            output.push_str(text);
        }
    }
}

#[derive(Default)]
struct HtmlSink(RefCell<HtmlContent>);

fn block_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "li"
            | "ul"
            | "ol"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "br"
            | "hr"
            | "tr"
            | "td"
            | "th"
            | "pre"
            | "blockquote"
            | "figcaption"
    )
}

fn void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

impl TokenSink for HtmlSink {
    type Handle = ();
    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<Self::Handle> {
        let mut content = self.0.borrow_mut();
        match token {
            Token::CharacterTokens(text) => content.append(text.as_ref()),
            Token::TagToken(tag) => {
                let name = tag.name.as_ref();
                if tag.kind == html5ever::tokenizer::EndTag {
                    if name == "title" {
                        content.title_open = false;
                    }
                    if content.excluded.last().is_some_and(|last| last == name) {
                        content.excluded.pop();
                    } else if content.excluded.is_empty() && name == "video" {
                        content.video_depth = content.video_depth.saturating_sub(1);
                    }
                    if block_tag(name) {
                        content.append("\n");
                    }
                } else {
                    let attr = |key: &str| {
                        tag.attrs
                            .iter()
                            .find(|item| {
                                let local: &str = item.name.local.as_ref();
                                local == key
                            })
                            .map(|item| item.value.as_ref())
                    };
                    if name == "body" && content.excluded.last().is_some_and(|last| last == "head")
                    {
                        content.excluded.pop();
                    }
                    let hidden = attr("hidden").is_some()
                        || attr("inert").is_some()
                        || attr("aria-hidden")
                            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
                        || attr("style").is_some_and(|style| {
                            let style = style
                                .to_ascii_lowercase()
                                .chars()
                                .filter(|c| !c.is_whitespace())
                                .collect::<String>();
                            style.contains("display:none") || style.contains("visibility:hidden")
                        });
                    if name == "title"
                        && !hidden
                        && (content.excluded.is_empty() || content.excluded.as_slice() == ["head"])
                        && content.title.is_empty()
                    {
                        content.title_open = true;
                        return TokenSinkResult::RawData(RawKind::Rcdata);
                    }
                    let raw = match name {
                        "script" => Some(RawKind::ScriptData),
                        "title" | "textarea" => Some(RawKind::Rcdata),
                        "style" | "iframe" | "noscript" | "noembed" | "noframes" | "xmp" => {
                            Some(RawKind::Rawtext)
                        }
                        _ => None,
                    };
                    let excluded = hidden
                        || raw.is_some()
                        || matches!(
                            name,
                            "head"
                                | "template"
                                | "svg"
                                | "math"
                                | "object"
                                | "canvas"
                                | "select"
                                | "button"
                        );
                    if name == "plaintext" {
                        content.excluded.push(name.into());
                        return TokenSinkResult::Plaintext;
                    }
                    if (excluded || content.excluded.last().is_some_and(|last| last == name))
                        && !void_tag(name)
                    {
                        if content.excluded.len() >= 1024 {
                            content.overflow = true;
                        } else {
                            content.excluded.push(name.into());
                        }
                    } else if content.excluded.is_empty() {
                        if block_tag(name) {
                            content.append("\n");
                        }
                        if name == "video" {
                            content.video_depth += 1;
                        }
                        if name == "track"
                            && content.video_depth > 0
                            && content.tracks.len() < 16
                            && attr("kind").is_some_and(|value| {
                                value.eq_ignore_ascii_case("captions")
                                    || value.eq_ignore_ascii_case("subtitles")
                            })
                            && let Some(src) =
                                attr("src").filter(|src| !src.is_empty() && src.len() <= MAX_URL)
                        {
                            content.tracks.push((src.into(), attr("default").is_some()));
                        }
                    }
                    if let Some(raw) = raw {
                        return TokenSinkResult::RawData(raw);
                    }
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn parse_html(text: &str) -> Result<HtmlContent> {
    ensure!(text.len() <= MAX_BYTES, "web_limit");
    ensure!(!text.contains('\0'), "web_format");
    let tokenizer = Tokenizer::new(HtmlSink::default(), Default::default());
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(text));
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    let mut content = tokenizer.sink.0.into_inner();
    ensure!(!content.overflow, "web_limit");
    content.text = text_lines(&content.text);
    content.title = text_lines(&content.title);
    Ok(content)
}

fn timestamp(value: &str, vtt: bool) -> Option<u64> {
    let separator = if vtt { '.' } else { ',' };
    let (clock, millis) = value.rsplit_once(separator)?;
    if millis.len() != 3 || !millis.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let fields = clock.split(':').collect::<Vec<_>>();
    if !(fields.len() == 3 || vtt && fields.len() == 2)
        || fields
            .iter()
            .any(|field| field.len() < 2 || !field.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let seconds = fields[fields.len() - 1].parse::<u64>().ok()?;
    let minutes = fields[fields.len() - 2].parse::<u64>().ok()?;
    if seconds >= 60
        || minutes >= 60
        || fields[fields.len() - 1].len() != 2
        || fields[fields.len() - 2].len() != 2
    {
        return None;
    }
    let hours = if fields.len() == 3 {
        fields[0].parse::<u64>().ok()?
    } else {
        0
    };
    hours
        .checked_mul(3600)?
        .checked_add(minutes * 60 + seconds)?
        .checked_mul(1000)?
        .checked_add(millis.parse().ok()?)
}

fn strip_vtt_timestamps(mut text: &str) -> String {
    let mut result = String::new();
    while let Some(open) = text.find('<') {
        result.push_str(&text[..open]);
        text = &text[open..];
        if let Some(close) = text.as_bytes().iter().take(32).position(|&b| b == b'>')
            && timestamp(&text[1..close], true).is_some()
        {
            text = &text[close + 1..];
        } else {
            result.push('<');
            text = &text[1..];
        }
    }
    result.push_str(text);
    result
}

pub(super) fn subtitles(text: &str, format: &str) -> Result<String> {
    ensure!(text.len() <= MAX_BYTES, "web_limit");
    ensure!(!text.contains('\0'), "subtitles");
    let format = format.trim_start_matches('.').to_ascii_lowercase();
    ensure!(matches!(format.as_str(), "vtt" | "srt"), "subtitles");
    let vtt = format == "vtt";
    let normalized = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut lines = normalized.lines();
    if vtt {
        let header = lines.next().ok_or_else(|| anyhow!("subtitles"))?;
        ensure!(
            header == "WEBVTT" || header.starts_with("WEBVTT ") || header.starts_with("WEBVTT\t"),
            "subtitles"
        );
        for line in lines.by_ref() {
            if line.trim().is_empty() {
                break;
            }
        }
    }
    let mut block = Vec::new();
    let mut output = String::new();
    let mut previous = String::new();
    for line in lines.chain(std::iter::once("")) {
        if !line.trim().is_empty() {
            block.push(line);
            continue;
        }
        if block.is_empty() {
            continue;
        }
        if vtt
            && (block[0] == "NOTE"
                || block[0].starts_with("NOTE ")
                || block[0].starts_with("NOTE\t")
                || matches!(block[0], "STYLE" | "REGION"))
        {
            block.clear();
            continue;
        }
        let timing = block
            .iter()
            .take(2)
            .position(|line| line.contains("-->"))
            .ok_or_else(|| anyhow!("subtitles"))?;
        if !vtt && timing == 1 {
            ensure!(
                block[0].trim().bytes().all(|b| b.is_ascii_digit()),
                "subtitles"
            );
        }
        let (start, end) = block[timing]
            .split_once("-->")
            .ok_or_else(|| anyhow!("subtitles"))?;
        let start = timestamp(start.trim(), vtt).ok_or_else(|| anyhow!("subtitles"))?;
        let end = timestamp(end.split_whitespace().next().unwrap_or(""), vtt)
            .ok_or_else(|| anyhow!("subtitles"))?;
        ensure!(end >= start, "subtitles");
        let cue = block[timing + 1..].join("\n");
        let cue = if vtt { strip_vtt_timestamps(&cue) } else { cue };
        let clean = parse_html(&cue)?.text;
        if !clean.is_empty() && clean != previous {
            ensure!(
                output.len().saturating_add(clean.len()).saturating_add(1) <= MAX_BYTES,
                "web_limit"
            );
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(&clean);
            previous = clean;
        }
        block.clear();
    }
    ensure!(!output.is_empty(), "web_empty");
    Ok(output)
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DocumentFormat {
    Html,
    Text,
    Vtt,
    Srt,
}

#[cfg(any(windows, test))]
fn format_for(content_type: &str, url: &Url) -> Result<DocumentFormat> {
    let mut parts = content_type.split(';');
    let media = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
    for parameter in parts {
        if let Some((name, value)) = parameter.split_once('=')
            && name.trim().eq_ignore_ascii_case("charset")
        {
            let value = value.trim().trim_matches('"');
            ensure!(
                value.eq_ignore_ascii_case("utf-8")
                    || value.eq_ignore_ascii_case("utf8")
                    || value.eq_ignore_ascii_case("us-ascii"),
                "web_format"
            );
        }
    }
    let path = url.path().to_ascii_lowercase();
    Ok(match media.as_str() {
        "text/html" | "application/xhtml+xml" => DocumentFormat::Html,
        "text/vtt" => DocumentFormat::Vtt,
        "application/x-subrip" | "application/srt" | "text/srt" | "text/x-srt" => {
            DocumentFormat::Srt
        }
        "text/plain" if path.ends_with(".vtt") => DocumentFormat::Vtt,
        "text/plain" if path.ends_with(".srt") => DocumentFormat::Srt,
        "text/plain" => DocumentFormat::Text,
        _ => return Err(anyhow!("web_format")),
    })
}

struct Response {
    url: Url,
    format: DocumentFormat,
    text: String,
}

#[cfg(not(windows))]
fn fetch(_url: Url, _deadline: std::time::Instant) -> Result<Response> {
    Err(anyhow!("web_fetch"))
}

pub(super) fn load(input: &str) -> Result<WebDocument> {
    let url = validate_url(input)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let response = fetch(url, deadline)?;
    let mut name = response.url.host_str().unwrap_or("Web text").to_owned();
    let text = match response.format {
        DocumentFormat::Html => {
            let mut parsed = parse_html(&response.text)?;
            if !parsed.title.is_empty() {
                name = parsed.title;
            }
            // Only one explicitly identified caption track is read. Nothing
            // from video/audio src, scripts, frames or ordinary links is fetched.
            if let Some((src, _)) = parsed
                .tracks
                .iter()
                .find(|(_, default)| *default)
                .or_else(|| parsed.tracks.first())
            {
                let track = follow_url(&response.url, src)?;
                let captions = fetch(track, deadline)?;
                let captions = match captions.format {
                    DocumentFormat::Vtt => subtitles(&captions.text, "vtt")?,
                    DocumentFormat::Srt => subtitles(&captions.text, "srt")?,
                    DocumentFormat::Text
                        if captions
                            .text
                            .trim_start_matches('\u{feff}')
                            .starts_with("WEBVTT") =>
                    {
                        subtitles(&captions.text, "vtt")?
                    }
                    _ => return Err(anyhow!("web_format")),
                };
                ensure!(
                    parsed
                        .text
                        .len()
                        .saturating_add(captions.len())
                        .saturating_add(1)
                        <= MAX_BYTES,
                    "web_limit"
                );
                if !parsed.text.is_empty() {
                    parsed.text.push('\n');
                }
                parsed.text.push_str(&captions);
                name.push_str(" (captions)");
            }
            parsed.text
        }
        DocumentFormat::Text => text_lines(response.text.trim_start_matches('\u{feff}')),
        DocumentFormat::Vtt => subtitles(&response.text, "vtt")?,
        DocumentFormat::Srt => subtitles(&response.text, "srt")?,
    };
    ensure!(!text.is_empty(), "web_empty");
    let name = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(64)
        .collect();
    Ok(WebDocument {
        name,
        text,
        origin: stored_origin(&response.url),
    })
}

#[cfg(windows)]
fn fetch(url: Url, deadline: std::time::Instant) -> Result<Response> {
    native::fetch(url, deadline)
}

pub(super) fn vision_weights() -> Result<Vec<u8>> {
    #[cfg(windows)]
    return native::model();
    #[cfg(not(windows))]
    Err(anyhow!("vision_download"))
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        ffi::c_void,
        net::ToSocketAddrs,
        ptr,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::Networking::WinHttp::*,
        core::{HRESULT, PCWSTR, w},
    };

    struct Handle(*mut c_void);
    impl Handle {
        fn new(value: *mut c_void) -> Result<Self> {
            ensure!(!value.is_null(), "web_fetch");
            Ok(Self(value))
        }
        fn option(&self, key: u32, value: &[u8]) -> Result<()> {
            // SAFETY: The handle is owned, valid and used synchronously. WinHTTP
            // copies the option bytes during this call.
            unsafe { WinHttpSetOption(Some(self.0.cast_const()), key, Some(value)) }
                .map_err(|_| anyhow!("web_fetch"))
        }
        fn number(&self, key: u32, value: u32) -> Result<()> {
            self.option(key, &value.to_ne_bytes())
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: Each successful open is wrapped once and closed once.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn time_left(deadline: Instant) -> Result<Duration> {
        let left = deadline.saturating_duration_since(Instant::now());
        ensure!(!left.is_zero(), "web_fetch");
        Ok(left)
    }

    fn resolve(url: &Url, deadline: Instant) -> Result<IpAddr> {
        let host = match url.host().ok_or_else(|| anyhow!("web_url"))? {
            Host::Ipv4(address) => return Ok(address.into()),
            Host::Ipv6(address) => return Ok(address.into()),
            Host::Domain(host) => host.to_owned(),
        };
        let port = url
            .port_or_known_default()
            .ok_or_else(|| anyhow!("web_url"))?;
        let (sender, receiver) = mpsc::sync_channel(1);
        // The system resolver has its own retry policy. Keep the synchronous
        // ingestion request bounded even when that resolver stalls.
        std::thread::Builder::new()
            .spawn(move || {
                let resolved = (host.as_str(), port).to_socket_addrs().map(|addresses| {
                    addresses
                        .take(65)
                        .map(|address| address.ip())
                        .collect::<Vec<_>>()
                });
                let _ = sender.send(resolved);
            })
            .map_err(|_| anyhow!("web_fetch"))?;
        let addresses = receiver
            .recv_timeout(time_left(deadline)?.min(Duration::from_secs(5)))
            .map_err(|_| anyhow!("web_fetch"))?
            .map_err(|_| anyhow!("web_fetch"))?;
        ensure!(
            !addresses.is_empty()
                && addresses.len() <= 64
                && addresses.iter().copied().all(public_ip),
            "web_url"
        );
        Ok(*addresses
            .iter()
            .find(|address| address.is_ipv4())
            .unwrap_or(&addresses[0]))
    }

    fn header(request: &Handle, kind: u32) -> Result<Option<String>> {
        let mut buffer = [0u16; 4096];
        let mut length = (buffer.len() * 2) as u32;
        let mut index = 0;
        // SAFETY: The query buffer is aligned and its byte size is supplied.
        let result = unsafe {
            WinHttpQueryHeaders(
                request.0,
                kind,
                PCWSTR::null(),
                Some(buffer.as_mut_ptr().cast()),
                &mut length,
                &mut index,
            )
        };
        if let Err(error) = result {
            if error.code() == HRESULT::from_win32(ERROR_WINHTTP_HEADER_NOT_FOUND) {
                return Ok(None);
            }
            return Err(anyhow!("web_fetch"));
        }
        ensure!(
            length as usize <= buffer.len() * 2 && length.is_multiple_of(2),
            "web_fetch"
        );
        let value = &buffer[..length as usize / 2];
        let end = value.iter().position(|&ch| ch == 0).unwrap_or(value.len());
        Ok(Some(
            String::from_utf16(&value[..end]).map_err(|_| anyhow!("web_format"))?,
        ))
    }

    enum Download {
        Redirect(String),
        Content(DocumentFormat, String),
        Model(Vec<u8>),
    }

    fn request(url: &Url, deadline: Instant, model: bool) -> Result<Download> {
        let pinned = resolve(url, deadline)?;
        ensure!(public_ip(pinned), "web_url");
        let hostname = match url.host().ok_or_else(|| anyhow!("web_url"))? {
            Host::Domain(host) => host.to_owned(),
            Host::Ipv4(address) => address.to_string(),
            Host::Ipv6(address) => address.to_string(),
        };
        let hostname = utf16(&hostname);
        let port = url
            .port_or_known_default()
            .ok_or_else(|| anyhow!("web_url"))?;
        let mut path = url.path().to_owned();
        if let Some(query) = url.query() {
            path.push('?');
            path.push_str(query);
        }
        let path = utf16(&path);
        let secure = url.scheme() == "https";
        let millis = time_left(deadline)?
            .min(Duration::from_secs(if model { 15 } else { 5 }))
            .as_millis()
            .max(1) as i32;
        // SAFETY: Synchronous WinHTTP handles are scoped in dependency order.
        // UTF-16 inputs remain alive during calls and no pointers are retained.
        let session = Handle::new(unsafe {
            WinHttpOpen(
                w!("HREN-Studio"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        })?;
        unsafe { WinHttpSetTimeouts(session.0, millis, millis, millis, millis) }
            .map_err(|_| anyhow!("web_fetch"))?;
        session.number(WINHTTP_OPTION_CONNECT_RETRIES, 1)?;
        session.number(
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        )?;
        let connection =
            Handle::new(unsafe { WinHttpConnect(session.0, PCWSTR(hostname.as_ptr()), port, 0) })?;
        let flags = if secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                flags,
            )
        })?;
        request.number(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS,
        )?;
        request.number(
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
        )?;
        request.number(
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        )?;
        request.number(WINHTTP_OPTION_REJECT_USERPWD_IN_URL, 1)?;
        request.number(WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, 64 * 1024)?;
        if matches!(url.host(), Some(Host::Domain(_))) {
            // Windows 11 can resolve the logical request hostname through a
            // caller-provided name. A numeric address pins this request to a
            // checked public endpoint across a DNS change, preserving TLS
            // validation and the original HTTP Host. Fail closed if unavailable.
            let address = utf16(&pinned.to_string())
                .into_iter()
                .flat_map(u16::to_ne_bytes)
                .collect::<Vec<_>>();
            request.option(WINHTTP_OPTION_RESOLUTION_HOSTNAME, &address)?;
        }
        time_left(deadline)?;
        let accept = if model {
            "*/*"
        } else {
            "text/html, application/xhtml+xml, text/plain, text/vtt, application/x-subrip, application/srt"
        };
        let headers = format!("Accept: {accept}\r\nAccept-Encoding: identity\r\n")
            .encode_utf16()
            .collect::<Vec<_>>();
        unsafe { WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0) }
            .map_err(|_| anyhow!("web_fetch"))?;
        time_left(deadline)?;
        unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) }
            .map_err(|_| anyhow!("web_fetch"))?;
        time_left(deadline)?;
        let mut status = 0u32;
        let mut length = 4u32;
        let mut index = 0u32;
        unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut length,
                &mut index,
            )
        }
        .map_err(|_| anyhow!("web_fetch"))?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(Download::Redirect(
                header(&request, WINHTTP_QUERY_LOCATION)?.ok_or_else(|| anyhow!("web_fetch"))?,
            ));
        }
        ensure!(status == 200, "web_fetch");
        let (limit, format) = if model {
            (super::super::vision::SIZE, None)
        } else {
            (
                MAX_BYTES,
                Some(format_for(
                    &header(&request, WINHTTP_QUERY_CONTENT_TYPE)?
                        .ok_or_else(|| anyhow!("web_format"))?,
                    url,
                )?),
            )
        };
        ensure!(
            header(&request, WINHTTP_QUERY_CONTENT_ENCODING)?
                .is_none_or(|encoding| encoding.trim().eq_ignore_ascii_case("identity")),
            "web_format"
        );
        if let Some(length) = header(&request, WINHTTP_QUERY_CONTENT_LENGTH)? {
            ensure!(
                length
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| anyhow!("web_format"))?
                    <= limit as u64,
                "web_limit"
            );
        }
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 16 * 1024];
        loop {
            time_left(deadline)?;
            let mut read = 0u32;
            unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
            }
            .map_err(|_| anyhow!("web_fetch"))?;
            time_left(deadline)?;
            if read == 0 {
                break;
            }
            ensure!(
                read as usize <= buffer.len() && bytes.len().saturating_add(read as usize) <= limit,
                "web_limit"
            );
            bytes.extend_from_slice(&buffer[..read as usize]);
        }
        let Some(format) = format else {
            return Ok(Download::Model(bytes));
        };
        let text = String::from_utf8(bytes).map_err(|_| anyhow!("web_format"))?;
        ensure!(!text.contains('\0'), "web_format");
        Ok(Download::Content(format, text))
    }

    // The binary path accepts no caller-supplied URL and is separate from
    // ordinary public text imports. Apply the same DNS, TLS and redirect checks.
    pub(super) fn model() -> Result<Vec<u8>> {
        let mut url = validate_url(super::super::vision::URL)?;
        let deadline = Instant::now() + Duration::from_secs(180);
        for _ in 0..5 {
            let host = url.host_str().ok_or_else(|| anyhow!("web_url"))?;
            ensure!(
                url.scheme() == "https"
                    && (host == "huggingface.co"
                        || host.ends_with(".huggingface.co")
                        || host.ends_with(".hf.co")),
                "web_url"
            );
            match request(&url, deadline, true)? {
                Download::Model(bytes) => return Ok(bytes),
                Download::Redirect(location) => url = follow_url(&url, &location)?,
                Download::Content(..) => return Err(anyhow!("web_format")),
            }
        }
        Err(anyhow!("web_fetch"))
    }

    pub(super) fn fetch(mut url: Url, deadline: Instant) -> Result<Response> {
        for redirects in 0..=4 {
            match request(&url, deadline, false)? {
                Download::Model(_) => return Err(anyhow!("web_format")),
                Download::Content(format, text) => return Ok(Response { url, format, text }),
                Download::Redirect(location) => {
                    ensure!(redirects < 4, "web_fetch");
                    url = follow_url(&url, &location)?;
                }
            }
        }
        Err(anyhow!("web_fetch"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_urls_and_redirects_reject_private_or_credential_targets() -> Result<()> {
        let url = validate_url("https://example.com/lesson?temporary_token=hidden#page")?;
        assert_eq!(stored_origin(&url), "https://example.com/lesson");
        assert_eq!(
            follow_url(&url, "/captions.vtt")?.as_str(),
            "https://example.com/captions.vtt"
        );
        for invalid in [
            "file:///C:/test.txt",
            "ftp://example.com/video",
            "http://localhost/",
            "http://127.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fc00::1]/",
            "https://user:pass@example.com/",
            "http://host.local/",
            "https://example.com:8443/",
            "https://example.com\\fake/",
        ] {
            assert!(validate_url(invalid).is_err(), "{invalid}");
        }
        assert!(follow_url(&url, "http://example.com/captions.vtt").is_err());
        assert!(follow_url(&url, "//127.0.0.1/private").is_err());
        assert!(validate_url("https://8.8.8.8/").is_ok());
        assert!(validate_url("https://[2606:4700::1111]/").is_ok());
        Ok(())
    }

    #[test]
    fn html_reads_visible_text_and_explicit_video_captions_only() -> Result<()> {
        let html = r#"<!doctype html><html><head><title>Learning &amp; practice</title><style>body{display:none}</style></head>
            <body><p>Read the <b>lesson</b> &#169;</p><script>var x='<video><track kind="captions" src="private.vtt"></video>';</script>
            <div hidden>Hidden words</div><template><video><track kind="subtitles" src="hidden.vtt"></video></template>
            <video src="media.mp4"><source src="media.webm"><track kind="metadata" src="metadata.txt"><track kind="subtitles" src="english.vtt"><track kind="captions" src="russian.vtt" default></video>
            <track kind="captions" src="outside.vtt"><p>Second paragraph</p></body></html>"#;
        let parsed = parse_html(html)?;
        assert_eq!(parsed.title, "Learning & practice");
        assert_eq!(parsed.text, "Read the lesson ©\nSecond paragraph");
        assert_eq!(
            parsed.tracks,
            vec![("english.vtt".into(), false), ("russian.vtt".into(), true)]
        );
        Ok(())
    }

    #[test]
    fn caption_formats_strip_timing_markup_and_identical_rolling_cues() -> Result<()> {
        let vtt = "\u{feff}WEBVTT\r\n\r\nNOTE internal cue note\r\nignore this\r\n\r\n1\r\n00:00.000 --> 00:01.500 align:start\r\n<v Speaker>Hello &amp; <00:00.500>world.</v>\r\n\r\n00:01.500 --> 00:02.500\r\n<v Speaker>Hello &amp; world.</v>\r\n\r\n00:02.500 --> 00:03.500\r\nNext <b>sentence.</b>";
        assert_eq!(subtitles(vtt, "vtt")?, "Hello & world.\nNext sentence.");
        let srt = "1\n00:00:00,000 --> 00:00:01,000\n<i>First cue</i>\n\n2\n00:00:01,000 --> 00:00:02,000\nВторой текст";
        assert_eq!(subtitles(srt, ".srt")?, "First cue\nВторой текст");
        assert!(subtitles("1\n00:00:02,000 --> 00:00:01,000\nBackwards", "srt").is_err());
        assert!(subtitles("WEBVTT\n\n00:99.000 --> 00:01.000\nBad", "vtt").is_err());
        assert!(subtitles("not subtitles", "srt").is_err());
        let url = validate_url("https://example.com/captions.vtt")?;
        assert_eq!(
            format_for("text/plain; charset=UTF-8", &url)?,
            DocumentFormat::Vtt
        );
        assert!(format_for("video/mp4", &url).is_err());
        assert!(format_for("text/plain; charset=windows-1252", &url).is_err());
        Ok(())
    }
}
