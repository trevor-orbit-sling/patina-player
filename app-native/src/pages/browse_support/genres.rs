use super::{Collection, Entry, Ordering, actions::counted, project};
use pp_app::{
    App, Failure,
    library::{Browse, Genre, Page},
};

pub const COLLECTION: Collection = Collection {
    route: "Genres",
    detail: "Genre",
    settings: "genres",
    one: "genre",
    many: "genres",
    grid: false,
    sorts: &[
        Ordering("name", "Name", false),
        Ordering("albumCount", "Albums", true),
        Ordering("trackCount", "Tracks", true),
    ],
};

pub async fn read(app: &App, request: Browse) -> Result<Page<Entry>, Failure> {
    Ok(project(app.library().genres(Some(request)).await?))
}

impl From<Genre> for Entry {
    fn from(row: Genre) -> Self {
        Self {
            id: row.id,
            title: row.name,
            subtitle: format!(
                "{} · {}",
                counted(row.album_count, "album", "albums"),
                counted(row.track_count, "track", "tracks")
            ),
            metadata: String::new(),
            artist_id: String::new(),
            cover_id: None,
            favourite: false,
        }
    }
}
