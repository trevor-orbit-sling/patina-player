use crate::{Error, Result};
use futures_util::StreamExt;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
static TOKEN: AtomicU64 = AtomicU64::new(0);

/// An OpenFile request grants access to read the selected folder. A dismissed
/// chooser returns None. An unavailable portal lets the UI offer a path field.
pub async fn choose_music_folder() -> Result<Option<PathBuf>> {
    let connection = zbus::Connection::session().await?;
    let chooser = zbus::Proxy::new(&connection, NAME, PATH, CHOOSER).await?;
    if chooser.get_property::<u32>("version").await? < 3 {
        return Err(Error::new(
            "The desktop file chooser does not support folders.",
        ));
    }
    let token = format!("patina_{}", TOKEN.fetch_add(1, Relaxed));
    let sender = connection
        .unique_name()
        .ok_or_else(|| Error::new("No desktop bus name"))?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let request_path = format!("{PATH}/request/{sender}/{token}");
    let request = zbus::Proxy::new(&connection, NAME, request_path.as_str(), REQUEST).await?;
    let mut responses = request.receive_signal("Response").await?;
    let options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("directory", Value::from(true)),
        ("multiple", Value::from(false)),
    ]);
    let handle: OwnedObjectPath = chooser
        .call("OpenFile", &("", "Choose a music folder", options))
        .await?;
    if handle.as_str() != request_path {
        return Err(Error::new("Unexpected desktop file chooser reply"));
    }
    let response = responses
        .next()
        .await
        .ok_or_else(|| Error::new("The desktop file chooser disconnected"))?;
    let (code, mut values): (u32, HashMap<String, OwnedValue>) = response.body().deserialize()?;
    match code {
        0 => {
            let path = values
                .remove("uris")
                .and_then(|uris| Vec::<String>::try_from(uris).ok())
                .and_then(|uris| uris.into_iter().next())
                .and_then(|uri| url::Url::parse(&uri).ok())
                .and_then(|uri| uri.to_file_path().ok());
            path.map(Some)
                .ok_or_else(|| Error::new("No local folder returned"))
        }
        1 => Ok(None),
        _ => Err(Error::new("The desktop file chooser could not open")),
    }
}
