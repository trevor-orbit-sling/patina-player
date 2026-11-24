//! Redact credential-bearing fields in diagnostic text before it leaves the process.
use regex::Regex;
use std::sync::OnceLock;

pub fn redact_text(input: &str) -> String {
    static QUERY: OnceLock<Regex> = OnceLock::new();
    static FIELD: OnceLock<Regex> = OnceLock::new();
    static QUOTED: OnceLock<Regex> = OnceLock::new();
    static ENCODED: OnceLock<Regex> = OnceLock::new();
    static USERINFO: OnceLock<Regex> = OnceLock::new();
    let query = QUERY.get_or_init(|| {
        Regex::new(r#"(?i)([?&;](?:u|p|t|s|apikey|password)\s*=)[^&;\s#"']*"#).unwrap()
    });
    let quoted = QUOTED.get_or_init(|| {
        Regex::new(
            r#"(?i)(["']?[a-z0-9_]*(?:password|apikey|token|salt)["']?\s*[:=]\s*["'])[^"'\r\n]*"#,
        )
        .unwrap()
    });
    let field = FIELD.get_or_init(|| {
        Regex::new(
            r#"(?i)(["']?[a-z0-9_]*(?:password|apikey|token|salt)["']?\s*[:=]\s*)[^"'\s,}&;]+"#,
        )
        .unwrap()
    });
    let encoded = ENCODED.get_or_init(|| Regex::new(r"(?i)enc(?::|%3a)[a-z0-9%]+\b").unwrap());
    let userinfo = USERINFO.get_or_init(|| Regex::new(r"(?i)(https?://)[^/@\s]+@").unwrap());
    let text = query.replace_all(input, "${1}[redacted]");
    let text = quoted.replace_all(&text, "${1}[redacted]");
    let text = field.replace_all(&text, "${1}[redacted]");
    let text = encoded.replace_all(&text, "[redacted]");
    userinfo.replace_all(&text, "${1}[redacted]@").into_owned()
}

#[cfg(test)]
mod tests {
    use super::redact_text;
    #[test]
    fn subsonic_urls_and_fields_are_redacted() {
        let cases = [
            "http://localhost:4533/rest/ping.view?v=1.16.1&c=patina-player&u=alice&t=abc123&s=deadbeef&f=json",
            "https://user:pass@example.test/rest/stream.view?id=42&p=enc:736563726574&apiKey=myKey&password=plain",
            r#"{"password":"patina-dev-only","message":"bad"}"#,
            r#"{"userPassword":"two words secret"}"#,
        ];
        for text in cases {
            let redacted = redact_text(text);
            for secret in [
                "alice",
                "abc123",
                "deadbeef",
                "user:pass",
                "736563726574",
                "myKey",
                "plain",
                "patina-dev-only",
                "two words secret",
            ] {
                assert!(!redacted.contains(secret), "secret leaked in {redacted}");
            }
        }
        let output = redact_text(cases[0]);
        assert!(output.contains("c=patina-player"));
        assert!(output.contains("v=1.16.1"));
    }
}
