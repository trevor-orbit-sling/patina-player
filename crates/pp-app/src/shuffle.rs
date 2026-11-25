//! Shuffle selection is built once per session, without touching the music server.
use crate::prefs::{ShuffleFavour, ShuffleSettings};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub disc: i64,
    pub number: i64,
    pub quality: (bool, i64, i64, i64),
    pub favourite: bool,
    pub rating: i64,
    pub plays: i64,
    pub recent: bool,
    pub genres: Vec<String>,
}

fn key(text: &str) -> String {
    crate::library::fold(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Return weighted random order with each eligible recording present at most once.
pub(crate) fn select(
    mut rows: Vec<Candidate>,
    settings: &ShuffleSettings,
    rng: &mut fastrand::Rng,
) -> Vec<String> {
    let excluded: Vec<_> = settings.exclude_genres.iter().map(|s| key(s)).collect();
    rows.retain(|r| {
        !(settings.avoid_recent_days > 0 && r.recent)
            && !r.genres.iter().any(|g| excluded.contains(&key(g)))
    });
    if settings.skip_duplicates {
        let mut best: HashMap<(String, String), Candidate> = HashMap::new();
        for row in rows {
            let duplicate = (key(&row.title), key(&row.artist));
            match best.entry(duplicate) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(row);
                }
                std::collections::hash_map::Entry::Occupied(mut e)
                    if row.quality > e.get().quality =>
                {
                    e.insert(row);
                }
                _ => {}
            }
        }
        rows = best.into_values().collect();
    }
    // Exponential races produce weighted sampling without replacement.
    let mut ranked: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let weight = match settings.favour {
                ShuffleFavour::Off => 1.0,
                ShuffleFavour::Starred => {
                    if row.favourite {
                        4.0
                    } else {
                        1.0
                    }
                }
                ShuffleFavour::HighlyRated => {
                    if row.rating >= 4 {
                        4.0
                    } else {
                        1.0
                    }
                }
                ShuffleFavour::RarelyPlayed => 1.0 + 4.0 / (1.0 + row.plays.max(0) as f64),
            };
            let priority = -rng.f64().max(f64::MIN_POSITIVE).ln() / weight;
            (priority, row)
        })
        .collect();
    ranked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let rows: Vec<_> = ranked.into_iter().map(|(_, r)| r).collect();
    if settings.album_shuffle {
        let mut albums: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
        for row in rows {
            let album = if row.album.is_empty() {
                format!("track:{}", row.id)
            } else {
                row.album.clone()
            };
            albums.entry(album).or_default().push(row);
        }
        let mut albums: Vec<_> = albums.into_values().collect();
        rng.shuffle(&mut albums);
        for album in &mut albums {
            album.sort_by(|a, b| (a.disc, a.number, &a.id).cmp(&(b.disc, b.number, &b.id)));
        }
        return albums.into_iter().flatten().map(|r| r.id).collect();
    }
    let rows = if settings.spread_artists {
        // Within each artist use album slots first; the artist scheduler then interleaves groups.
        let mut artists: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
        for row in rows {
            let artist = if row.artist.is_empty() {
                format!("track:{}", row.id)
            } else {
                key(&row.artist)
            };
            artists.entry(artist).or_default().push(row);
        }
        let groups: Vec<_> = artists
            .into_values()
            .map(|group| {
                if settings.spread_albums {
                    spread(
                        group,
                        |r| {
                            if r.album.is_empty() {
                                format!("track:{}", r.id)
                            } else {
                                r.album.clone()
                            }
                        },
                        rng,
                    )
                } else {
                    group
                }
            })
            .collect();
        interleave(groups, rng)
    } else if settings.spread_albums {
        spread(
            rows,
            |r| {
                if r.album.is_empty() {
                    format!("track:{}", r.id)
                } else {
                    r.album.clone()
                }
            },
            rng,
        )
    } else {
        rows
    };
    rows.into_iter().map(|r| r.id).collect()
}

fn spread(
    rows: Vec<Candidate>,
    group: impl Fn(&Candidate) -> String,
    rng: &mut fastrand::Rng,
) -> Vec<Candidate> {
    let mut groups = BTreeMap::<String, Vec<Candidate>>::new();
    for row in rows {
        groups.entry(group(&row)).or_default().push(row);
    }
    interleave(groups.into_values().collect(), rng)
}

fn interleave(mut groups: Vec<Vec<Candidate>>, rng: &mut fastrand::Rng) -> Vec<Candidate> {
    let length: usize = groups.iter().map(Vec::len).sum();
    let mut slots = Vec::new();
    let mut due = BTreeSet::new();
    let mut counts = BTreeSet::new();
    for (i, members) in groups.iter_mut().enumerate() {
        members.reverse();
        let gap = length as f64 / members.len() as f64;
        let offset = rng.f64() * gap;
        let mut positions: Vec<u64> = (0..members.len())
            .map(|n| {
                ((offset + n as f64 * gap + (rng.f64() - 0.5) * gap * 0.2).max(0.0) * 1_000_000.0)
                    as u64
            })
            .collect();
        positions.reverse();
        due.insert((*positions.last().unwrap(), i));
        counts.insert((members.len(), i));
        slots.push(positions);
    }
    let mut result = Vec::with_capacity(length);
    let mut previous = None;
    while result.len() < length {
        let remaining = length - result.len();
        let &(largest, dominant) = counts.last().unwrap();
        let group = if largest > remaining / 2 && Some(dominant) != previous {
            dominant
        } else {
            due.iter()
                .find(|(_, i)| Some(*i) != previous)
                .or_else(|| due.first())
                .unwrap()
                .1
        };
        due.remove(&(slots[group].pop().unwrap(), group));
        counts.remove(&(groups[group].len(), group));
        result.push(groups[group].pop().unwrap());
        if let Some(&next) = slots[group].last() {
            due.insert((next, group));
            counts.insert((groups[group].len(), group));
        }
        previous = Some(group);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: &str, artist: &str, album: &str) -> Candidate {
        Candidate {
            id: id.into(),
            title: id.into(),
            artist: artist.into(),
            album: album.into(),
            disc: 1,
            number: 1,
            quality: (false, 16, 44100, 320),
            favourite: false,
            rating: 0,
            plays: 0,
            recent: false,
            genres: vec![],
        }
    }
    #[test]
    fn filters_duplicates_and_keeps_the_best_version() {
        let mut a = track("a", "Artist", "album");
        a.title = "Song".into();
        let mut b = a.clone();
        b.id = "b".into();
        b.quality.0 = true;
        let mut c = track("c", "Other", "album");
        c.recent = true;
        let mut d = track("d", "Other", "album");
        d.genres.push("Podcast".into());
        let settings = ShuffleSettings {
            exclude_genres: vec!["podcast".into()],
            ..Default::default()
        };
        assert_eq!(
            select(
                vec![a, b, c, d],
                &settings,
                &mut fastrand::Rng::with_seed(42)
            ),
            ["b"]
        );
    }
    #[test]
    fn album_shuffle_keeps_disc_and_track_order() {
        let mut rows = vec![
            track("b", "artist", "one"),
            track("a", "artist", "one"),
            track("c", "artist", "two"),
        ];
        rows[0].number = 2;
        rows[1].number = 1;
        let settings = ShuffleSettings {
            album_shuffle: true,
            ..Default::default()
        };
        let result = select(rows, &settings, &mut fastrand::Rng::with_seed(3));
        let a = result.iter().position(|s| s == "a").unwrap();
        assert_eq!(result[a + 1], "b");
    }
}
