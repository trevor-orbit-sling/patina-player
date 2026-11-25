use super::{
    Collection, Entry, Ordering,
    actions::{counted, duration},
    project,
};
use pp_app::{
    App, Failure,
    library::{Browse, Page, Playlist},
};

pub const COLLECTION: Collection = Collection {
    route: "Playlists",
    detail: "Playlist",
    settings: "playlists",
    one: "playlist",
    many: "playlists",
    grid: false,
    sorts: &[
        Ordering("name", "Name", false),
        Ordering("trackCount", "Tracks", true),
        Ordering("durationSecs", "Length", true),
    ],
};

pub async fn read(app: &App, request: Browse) -> Result<Page<Entry>, Failure> {
    Ok(project(app.library().playlists(Some(request)).await?))
}

impl From<Playlist> for Entry {
    fn from(row: Playlist) -> Self {
        Self {
            id: row.id,
            title: row.name,
            subtitle: format!(
                "{} · {}",
                counted(row.track_count, "track", "tracks"),
                duration(row.duration_secs)
            ),
            metadata: String::new(),
            artist_id: String::new(),
            cover_id: None,
            favourite: false,
        }
    }
}
