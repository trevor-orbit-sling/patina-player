//! Shuffle selection is built once per session, without touching the music server.
use crate::prefs::{ShuffleFavour, ShuffleSettings};
use std::collections::{BTreeMap, BTreeSet};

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
    pub order: usize,
}

pub(crate) fn key(text: &str) -> String {
    crate::library::fold(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Return weighted random order with each eligible recording present at most once.
pub(crate) fn select(
    rows: Vec<Candidate>,
    settings: &ShuffleSettings,
    rng: &mut fastrand::Rng,
) -> Vec<String> {
    select_after(rows, settings, rng, None)
}

pub(crate) fn select_after(
    mut rows: Vec<Candidate>,
    settings: &ShuffleSettings,
    rng: &mut fastrand::Rng,
    previous_artist: Option<&str>,
) -> Vec<String> {
    let excluded: Vec<_> = settings.exclude_genres.iter().map(|s| key(s)).collect();
    let recently_heard: BTreeSet<_> = if settings.skip_duplicates && settings.avoid_recent_days > 0
    {
        rows.iter()
            .filter(|r| r.recent && !r.title.is_empty() && !r.artist.is_empty())
            .map(|r| (key(&r.title), key(&r.artist)))
            .collect()
    } else {
        BTreeSet::new()
    };
    rows.retain(|r| {
        !(settings.avoid_recent_days > 0
            && (r.recent || recently_heard.contains(&(key(&r.title), key(&r.artist)))))
            && !r.genres.iter().any(|g| excluded.contains(&key(g)))
    });
    if settings.skip_duplicates {
        let mut best: BTreeMap<(String, String), Candidate> = BTreeMap::new();
        for row in rows {
            let duplicate = if row.title.is_empty() || row.artist.is_empty() {
                (row.id.clone(), format!("unknown:{}", row.id))
            } else {
                (key(&row.title), key(&row.artist))
            };
            match best.entry(duplicate) {
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(row);
                }
                std::collections::btree_map::Entry::Occupied(mut e)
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
    let rows: Vec<_> = ranked
        .into_iter()
        .enumerate()
        .map(|(order, (_, mut r))| {
            r.order = order;
            r
        })
        .collect();
    if settings.album_shuffle {
        let mut indices = BTreeMap::new();
        let mut albums: Vec<Vec<Candidate>> = Vec::new();
        // The first member is the album's weighted random priority.
        for row in rows {
            let album = if row.album.is_empty() {
                format!("track:{}", row.id)
            } else {
                row.album.clone()
            };
            let index = *indices.entry(album).or_insert_with(|| {
                albums.push(Vec::new());
                albums.len() - 1
            });
            albums[index].push(row);
        }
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
        let previous = previous_artist.and_then(|artist| {
            groups
                .iter()
                .position(|group| !artist.is_empty() && key(&group[0].artist) == key(artist))
        });
        interleave(groups, rng, previous)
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
    interleave(groups.into_values().collect(), rng, None)
}

fn interleave(
    mut groups: Vec<Vec<Candidate>>,
    rng: &mut fastrand::Rng,
    initial_previous: Option<usize>,
) -> Vec<Candidate> {
    let length: usize = groups.iter().map(Vec::len).sum();
    let universe = groups
        .iter()
        .flatten()
        .map(|row| row.order)
        .max()
        .unwrap_or(0)
        + 1;
    let mut slots = Vec::new();
    let mut due = BTreeSet::new();
    let mut counts = BTreeSet::new();
    for (i, members) in groups.iter_mut().enumerate() {
        members.reverse();
        let gap = length as f64 / members.len() as f64;
        // The group's best weighted rank sets its phase. The minimum of n ranks crowds towards
        // zero, so map it through the minimum's distribution to get an even 0..1 phase;
        // otherwise every large group starts at zero and ties fall back to alphabetical order.
        let best = members.iter().map(|r| r.order).min().unwrap_or(0) as f64 / universe as f64;
        let phase = 1.0 - (1.0 - best).powi(members.len() as i32);
        let offset = (0.1 + 0.8 * phase) * gap;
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
    let mut previous = initial_previous;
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
            order: 0,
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
    fn upcoming_shuffle_avoids_the_current_artist_when_possible() {
        let rows = vec![
            track("a", "A", "one"),
            track("b", "B", "two"),
            track("c", "B", "two"),
        ];
        for seed in 0..200 {
            let result = select_after(
                rows.clone(),
                &ShuffleSettings::default(),
                &mut fastrand::Rng::with_seed(seed),
                Some("A"),
            );
            assert_ne!(result[0], "a", "seed {seed}");
        }
    }
    #[test]
    fn starred_tracks_are_more_likely_to_appear_first() {
        let mut starred = track("star", "A", "one");
        starred.favourite = true;
        let other = track("other", "B", "two");
        let settings = ShuffleSettings {
            favour: ShuffleFavour::Starred,
            ..Default::default()
        };
        let first = (0..2000)
            .filter(|&seed| {
                select(
                    vec![starred.clone(), other.clone()],
                    &settings,
                    &mut fastrand::Rng::with_seed(seed),
                )[0] == "star"
            })
            .count();
        assert!(first > 1350, "starred first in {first} of 2000 sessions");
    }
    #[test]
    fn recent_play_blocks_an_unplayed_duplicate_version() {
        let mut heard = track("heard", "Artist", "album");
        heard.title = "Song".into();
        heard.recent = true;
        let mut other = heard.clone();
        other.id = "other".into();
        other.recent = false;
        assert!(
            select(
                vec![heard, other],
                &ShuffleSettings::default(),
                &mut fastrand::Rng::with_seed(1)
            )
            .is_empty()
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

    #[test]
    fn spread_artists_does_not_play_artists_alphabetically() {
        let rows: Vec<_> = (0..200)
            .flat_map(|a| {
                (0..20).map(move |t| {
                    track(
                        &format!("{a:03}-{t}"),
                        &format!("Artist {a:03}"),
                        &format!("Album {a:03}"),
                    )
                })
            })
            .collect();
        let settings = ShuffleSettings::default();
        let mut ascending = 0;
        let mut pairs = 0;
        for seed in 0..20 {
            let ids = select(rows.clone(), &settings, &mut fastrand::Rng::with_seed(seed));
            let artists: Vec<u32> = ids[..60]
                .iter()
                .map(|id| id[..3].parse().unwrap())
                .collect();
            for w in artists.windows(2) {
                pairs += 1;
                ascending += usize::from(w[1] > w[0]);
            }
        }
        let share = ascending as f64 / pairs as f64;
        assert!((0.35..0.65).contains(&share), "ascending share {share}");
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn skewed_library_10000_sessions() {
        let mut rows = Vec::new();
        for id in 0..100 {
            let artist = match id {
                0..40 => "A".to_string(),
                40..60 => "B".to_string(),
                60..75 => "C".to_string(),
                75..85 => "D".to_string(),
                _ => format!("single{id}"),
            };
            let album_index = match id {
                0..3 => 0,
                3..9 => 1,
                9..20 => 2,
                20..40 => 3,
                40..48 => 4,
                48..60 => 5,
                60..75 => 6,
                75..85 => 7,
                _ => id,
            };
            let album = format!("{artist}-{album_index}");
            rows.push(Candidate {
                id: format!("{id}"),
                title: format!("song{id}"),
                artist,
                album,
                disc: 1,
                number: id % 5 + 1,
                quality: (true, 16, 44100, 0),
                favourite: id % 7 == 0,
                rating: id % 6,
                plays: id % 12,
                recent: id == 98,
                order: 0,
                genres: if id == 99 {
                    vec!["Podcast".into()]
                } else {
                    vec![]
                },
            });
        }
        let mut duplicate = rows[5].clone();
        duplicate.id = "duplicate".into();
        duplicate.quality = (false, 0, 0, 320);
        rows.push(duplicate);
        let by_id: HashMap<_, _> = rows.iter().map(|r| (r.id.clone(), r)).collect();
        let settings = ShuffleSettings {
            exclude_genres: vec!["Podcast".into()],
            ..Default::default()
        };
        let mut max_gap = 0;
        let mut album_pairs = 0;
        let mut worst_artist_ratio: f64 = 0.0;
        let mut worst_album_ratio: f64 = 0.0;
        for seed in 0..10_000 {
            let result = select(rows.clone(), &settings, &mut fastrand::Rng::with_seed(seed));
            assert_eq!(result.len(), 98);
            assert_eq!(result.iter().collect::<HashSet<_>>().len(), 98);
            assert!(
                !result
                    .iter()
                    .any(|s| s == "98" || s == "99" || s == "duplicate")
            );
            assert!(
                result
                    .windows(2)
                    .all(|p| by_id[&p[0]].artist != by_id[&p[1]].artist),
                "seed {seed}"
            );
            album_pairs += result
                .windows(2)
                .filter(|p| by_id[&p[0]].album == by_id[&p[1]].album)
                .count();
            let positions: Vec<_> = result
                .iter()
                .enumerate()
                .filter_map(|(i, id)| (by_id[id].artist == "A").then_some(i))
                .collect();
            max_gap = max_gap.max(positions.windows(2).map(|p| p[1] - p[0]).max().unwrap());
            let mut artist_positions: HashMap<&str, Vec<usize>> = HashMap::new();
            let mut album_positions: HashMap<&str, Vec<usize>> = HashMap::new();
            for (i, id) in result.iter().enumerate() {
                artist_positions
                    .entry(&by_id[id].artist)
                    .or_default()
                    .push(i);
                album_positions.entry(&by_id[id].album).or_default().push(i);
            }
            for positions in artist_positions.values().filter(|p| p.len() > 1) {
                let gap = positions.windows(2).map(|p| p[1] - p[0]).max().unwrap();
                worst_artist_ratio = worst_artist_ratio
                    .max(gap as f64 * positions.len() as f64 / result.len() as f64);
            }
            for positions in album_positions.values().filter(|p| p.len() > 1) {
                let gap = positions.windows(2).map(|p| p[1] - p[0]).max().unwrap();
                worst_album_ratio = worst_album_ratio
                    .max(gap as f64 * positions.len() as f64 / result.len() as f64);
            }
        }
        eprintln!(
            "10,000 sessions: adjacent artist pairs 0; album pairs {album_pairs}; dominant gap {max_gap} (ideal 2.45); worst artist gap/ideal {worst_artist_ratio:.2}; worst album gap/ideal {worst_album_ratio:.2}; 98 eligible unique tracks each"
        );
        assert!(worst_artist_ratio <= 4.1);
        assert!(worst_album_ratio <= 5.0);
        assert!(max_gap <= 10);
        assert_eq!(album_pairs, 0);
    }
}
