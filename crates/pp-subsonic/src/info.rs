//! Safe projections of untrusted server-provided information.
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, io::Cursor};
use url::Url;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextLink {
    pub label: String,
    pub url: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlainInfo {
    pub paragraphs: Vec<String>,
    pub links: Vec<TextLink>,
}

/// External browsing is deliberately limited to these public reference sites.
pub fn allowed_external_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            ["last.fm", "musicbrainz.org", "wikipedia.org", "discogs.com"]
                .iter()
                .any(|domain| {
                    host == *domain
                        || host
                            .strip_suffix(domain)
                            .is_some_and(|prefix| prefix.ends_with('.'))
                })
        })
}

#[derive(Default)]
struct Sanitizer {
    result: PlainInfo,
    text: String,
    anchor: Option<(String, String)>,
    hidden: usize,
}
impl Sanitizer {
    fn flush(&mut self) {
        let text = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            self.result.paragraphs.push(text);
        }
        self.text.clear();
    }
    fn finish_anchor(&mut self) {
        if let Some((url, label)) = self.anchor.take() {
            let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            if allowed_external_url(&url) {
                self.result.links.push(TextLink {
                    label: label.clone(),
                    url,
                });
            }
            if !label
                .to_ascii_lowercase()
                .starts_with("read more on last.fm")
            {
                self.text.push_str(&label);
            }
        }
    }
}
struct Sink(RefCell<Sanitizer>);
impl TokenSink for Sink {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut s = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) => {
                let name = tag.name.as_ref();
                if matches!(
                    name,
                    "script" | "style" | "iframe" | "object" | "template" | "svg" | "math"
                ) {
                    if tag.kind == TagKind::StartTag {
                        s.hidden += 1;
                    } else {
                        s.hidden = s.hidden.saturating_sub(1);
                    }
                } else if s.hidden == 0 {
                    if name == "a" {
                        s.finish_anchor();
                        if tag.kind == TagKind::StartTag {
                            let url = tag
                                .attrs
                                .iter()
                                .find(|a| a.name.local.as_ref() == "href")
                                .map(|a| a.value.to_string())
                                .unwrap_or_default();
                            s.anchor = Some((url, String::new()));
                        }
                    } else if matches!(name, "p" | "br" | "div" | "li" | "h1" | "h2" | "h3") {
                        s.flush();
                    }
                }
            }
            Token::CharacterTokens(chars) if s.hidden == 0 => {
                if let Some((_, label)) = &mut s.anchor {
                    label.push_str(&chars);
                } else {
                    s.text.push_str(&chars);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}
/// Parse HTML as inert tokens; no markup is returned to the webview.
pub fn sanitize_info(input: &str) -> PlainInfo {
    let tokenizer = Tokenizer::new(
        Sink(RefCell::new(Sanitizer::default())),
        TokenizerOpts::default(),
    );
    let queue = BufferQueue::default();
    queue.push_back(input.into());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    let mut sink = tokenizer.sink.0.into_inner();
    sink.finish_anchor();
    sink.flush();
    sink.result
}

impl crate::Client {
    /// Download a passive raster image without credentials or redirects, and resize it before caching.
    pub async fn info_image(&self, address: &str) -> crate::Result<Vec<u8>> {
        let url = Url::parse(address).map_err(|_| crate::Error::Protocol("invalid image URL"))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(crate::Error::Protocol("invalid image URL"));
        }
        let mut response = self.http.get(url).send().await.map_err(crate::transport)?;
        if !response.status().is_success()
            || response
                .content_length()
                .is_some_and(|n| n > 12 * 1024 * 1024)
        {
            return Err(crate::Error::Protocol("invalid image response"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(crate::transport)? {
            if bytes.len() + chunk.len() > 12 * 1024 * 1024 {
                return Err(crate::Error::Protocol("image too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| crate::Error::Protocol("invalid image"))?;
        let mut reader = reader;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|_| crate::Error::Protocol("invalid image"))?
            .thumbnail(320, 320);
        let mut result = Cursor::new(Vec::new());
        image
            .write_to(&mut result, image::ImageFormat::Png)
            .map_err(|_| crate::Error::Protocol("invalid image"))?;
        Ok(result.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hostile_html_is_inert_and_entities_decode() {
        let result = sanitize_info(
            "<p>A &amp; B <script>alert(1)</script><img src=x onerror=evil> <a href='javascript:evil'>bad</a></p><p>Next <a href='https://www.last.fm/music/A'>Read more on Last.fm</a></p><iframe>hidden</iframe>",
        );
        assert_eq!(result.paragraphs, ["A & B bad", "Next"]);
        assert_eq!(result.links.len(), 1);
        assert!(result.links[0].url.starts_with("https://www.last.fm/"));
        assert!(!allowed_external_url("https://last.fm.evil.test/"));
        assert!(!allowed_external_url("https://last.fm@evil.test/"));
    }
}
