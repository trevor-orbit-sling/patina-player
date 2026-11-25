//! Tauri's passive raster protocol and binary IPC response.
use pp_app::{App, covers::SIZE};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry, http};

pub const SCHEME: &str = "patina-cover";

fn decode_id(hex: &str) -> Option<String> {
    if hex.is_empty() || hex.len() > 2048 || !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let digit = |c: u8| char::from(c).to_digit(16).map(|n| n as u8);
            Some(digit(pair[0])? << 4 | digit(pair[1])?)
        })
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

pub fn protocol(
    ctx: UriSchemeContext<'_, Wry>,
    request: http::Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let uri = request.uri();
    let parts = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    let route = match parts.as_slice() {
        ["art", size, id] if request.method() == http::Method::GET => size
            .parse::<u32>()
            .ok()
            .filter(|size| matches!(*size, 96 | 160 | SIZE | 640 | 1024))
            .zip(decode_id(id)),
        _ => None,
    };
    if let ["mock", id] = parts.as_slice()
        && request.method() == http::Method::GET
        && let Some(bytes) = demo_image(id)
    {
        responder.respond(image_response("image/png", bytes.to_vec()));
        return;
    }
    let info_key = match parts.as_slice() {
        ["info", key] if request.method() == http::Method::GET => Some((*key).to_owned()),
        _ => None,
    };
    tauri::async_runtime::spawn(async move {
        let core = app.state::<App>();
        let response = if let Some(key) = info_key {
            core.info()
                .cached_image_bytes(&key)
                .await
                .ok()
                .map(|bytes| {
                    http::Response::builder()
                        .header("Content-Type", "image/png")
                        .header("X-Content-Type-Options", "nosniff")
                        .body(bytes)
                        .expect("static headers")
                })
        } else if let Some((size, id)) = route {
            core.covers()
                .bytes(&id, size)
                .await
                .ok()
                .map(|cover| image_response(cover.mime, cover.bytes))
        } else {
            None
        };
        responder.respond(response.unwrap_or_else(|| {
            http::Response::builder()
                .status(404)
                .body(Vec::new())
                .expect("static response")
        }));
    });
}

fn image_response(mime: &'static str, bytes: Vec<u8>) -> http::Response<Vec<u8>> {
    http::Response::builder()
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(bytes)
        .expect("static headers")
}

fn demo_image(id: &str) -> Option<&'static [u8]> {
    macro_rules! images {
        ($($name:literal),+ $(,)?) => {
            match id {
                $($name => Some(include_bytes!(concat!("../../src/lib/api/mock/covers/", $name, ".png"))),)+
                _ => None,
            }
        };
    }
    images!(
        "agaetis",
        "blue",
        "dummy",
        "eden",
        "green",
        "heaven",
        "idler",
        "illinois",
        "kind",
        "knives",
        "lamp",
        "melody",
        "mezzanine",
        "mhtrtc",
        "nothing",
        "plantasia",
        "promises",
        "satchidananda",
        "saw",
        "untrue",
        "vespertine"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_responses_are_not_reused_across_accounts() {
        let response = image_response("image/png", Vec::new());
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    #[test]
    fn fixture_images_and_bounded_encoded_ids() {
        assert!(demo_image("blue").unwrap().starts_with(b"\x89PNG"));
        assert_eq!(decode_id("612f23").as_deref(), Some("a/#"));
        assert!(decode_id("../file").is_none());
        assert!(decode_id(&"aa".repeat(1025)).is_none());
    }
}
