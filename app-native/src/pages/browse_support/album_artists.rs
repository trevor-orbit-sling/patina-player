use super::{Collection, Entry, people, project};
use pp_app::{
    App, Failure,
    library::{Browse, Page},
};

pub const COLLECTION: Collection = Collection {
    route: "Album artists",
    detail: "Artist",
    settings: "album-artists",
    one: "album artist",
    many: "album artists",
    grid: true,
    sorts: people::SORTS,
};

pub async fn read(app: &App, request: Browse) -> Result<Page<Entry>, Failure> {
    Ok(project(app.library().album_artists(Some(request)).await?))
}
