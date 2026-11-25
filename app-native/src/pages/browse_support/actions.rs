use pp_app::{
    App, Failure,
    library::{Browse, Filter, Sort},
};

pub fn filter(kind: &str, id: String) -> Filter {
    let mut filter = Filter::default();
    match kind {
        "Album" => filter.album_id = Some(id),
        "Artist" => filter.artist_id = Some(id),
        "Genre" => filter.genre_id = Some(id),
        "Playlist" => filter.playlist_id = Some(id),
        _ => {}
    }
    filter
}

pub async fn tracks(app: &App, kind: &str, id: String) -> Result<Vec<String>, Failure> {
    match kind {
        "Track" => Ok(vec![id]),
        "Album" => app.library().album_track_ids(id).await,
        _ => {
            app.library()
                .track_ids(Some(Browse {
                    limit: Some(500),
                    sort: (kind == "Artist").then(|| Sort {
                        key: "album".into(),
                        descending: false,
                    }),
                    filter: filter(kind, id),
                    ..Default::default()
                }))
                .await
        }
    }
}

pub async fn play(app: &App, ids: Vec<String>, command: i32) -> Result<(), Failure> {
    if ids.is_empty() {
        return Ok(());
    }
    match command {
        1 => app.queue().play_next(ids).await,
        2 => app.queue().add(ids, None).await,
        _ => app.player().play_now(ids, None).await,
    }
}

pub fn count(mut number: i64) -> String {
    number = number.max(0);
    let digits = number.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

pub fn counted(number: i64, one: &str, many: &str) -> String {
    format!("{} {}", count(number), if number == 1 { one } else { many })
}

pub fn duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn split_album(id: &str) -> (&str, Option<&str>) {
    id.split_once('\n')
        .map_or((id, None), |(album, track)| (album, Some(track)))
}
