use super::{Collection, Entry, people, project};
use pp_app::{
    App, Failure,
    library::{Browse, Page},
};

pub const COLLECTION: Collection = Collection {
    route: "Artists",
    detail: "Artist",
    settings: "artists",
    one: "artist",
    many: "artists",
    grid: true,
    sorts: people::SORTS,
};

pub async fn read(app: &App, request: Browse) -> Result<Page<Entry>, Failure> {
    Ok(project(app.library().artists(Some(request)).await?))
}
