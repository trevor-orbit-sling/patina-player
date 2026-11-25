use super::actions::counted;
use super::{Entry, Ordering};
use pp_app::library::Artist;

pub const SORTS: &[Ordering] = &[
    Ordering("name", "Name", false),
    Ordering("albumCount", "Albums", true),
    Ordering("trackCount", "Tracks", true),
];

impl From<Artist> for Entry {
    fn from(artist: Artist) -> Self {
        Self {
            id: artist.id,
            title: artist.name,
            subtitle: format!(
                "{} · {}",
                counted(artist.album_count, "album", "albums"),
                counted(artist.track_count, "track", "tracks")
            ),
            metadata: String::new(),
            artist_id: String::new(),
            cover_id: artist.cover_id,
            favourite: false,
        }
    }
}
