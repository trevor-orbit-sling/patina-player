use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use crate::{ReplayGain, Source};

/// Stable for the lifetime of a player. Adding the same song twice gives two IDs.
pub type TrackId = usize;

#[derive(Clone)]
pub struct QueueItem {
    pub source: Arc<dyn Source>,
    /// Optional identifiers scoped to the server, used for shuffle and ReplayGain.
    pub artist: Option<String>,
    pub album: Option<String>,
    /// One-based track number, used to preserve contiguous album transitions.
    pub track_number: Option<u32>,
    /// Persistent track identifier for waveform caching, scoped to the server.
    pub waveform_key: Option<String>,
    pub duration: Option<Duration>,
    pub replay_gain: ReplayGain,
}

impl QueueItem {
    pub fn new(source: impl Source + 'static) -> Self {
        Self {
            source: Arc::new(source),
            artist: None,
            album: None,
            track_number: None,
            waveform_key: None,
            duration: None,
            replay_gain: ReplayGain::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Shuffle {
    #[default]
    Off,
    Random,
    AvoidSameArtist,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QueueSnapshot {
    pub tracks: Vec<TrackId>,
    pub current: Option<TrackId>,
    pub repeat: Repeat,
    pub shuffle: Shuffle,
}

#[derive(Default)]
pub(crate) struct Queue {
    pub(crate) items: HashMap<TrackId, QueueItem>,
    order: Vec<TrackId>,
    original: Vec<TrackId>,
    next_id: TrackId,
    pub(crate) repeat: Repeat,
    shuffle: Shuffle,
    play_next: Vec<TrackId>,
    play_next_anchor: Option<TrackId>,
}

impl Queue {
    pub(crate) fn snapshot(&self, current: Option<TrackId>) -> QueueSnapshot {
        QueueSnapshot {
            tracks: self.order.clone(),
            current,
            repeat: self.repeat,
            shuffle: self.shuffle,
        }
    }

    pub(crate) fn first(&self) -> Option<TrackId> {
        self.order.first().copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    fn index(&self, id: TrackId) -> Option<usize> {
        self.order.iter().position(|&track| track == id)
    }

    pub(crate) fn successor(&self, id: TrackId) -> Option<TrackId> {
        let i = self.index(id)?;
        match self.repeat {
            Repeat::One => Some(id),
            Repeat::All => Some(self.order[(i + 1) % self.len()]),
            Repeat::Off => self.order.get(i + 1).copied(),
        }
    }

    pub(crate) fn previous(&self, id: TrackId) -> Option<TrackId> {
        self.index(id)
            .and_then(|i| i.checked_sub(1))
            .map(|i| self.order[i])
    }

    pub(crate) fn insert(&mut self, index: usize, item: QueueItem) -> TrackId {
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(id, item);
        let index = index.min(self.len());
        self.insert_in_original(id, self.order.get(index).copied());
        self.order.insert(index, id);
        id
    }

    fn insert_in_original(&mut self, id: TrackId, before: Option<TrackId>) {
        let i = before
            .and_then(|next| self.original.iter().position(|&track| track == next))
            .unwrap_or(self.original.len());
        self.original.insert(i, id);
    }

    pub(crate) fn play_next(
        &mut self,
        current: Option<TrackId>,
        items: impl IntoIterator<Item = QueueItem>,
    ) -> Vec<TrackId> {
        if self.play_next_anchor != current {
            self.play_next.clear();
            self.play_next_anchor = current;
        }
        let after = self.play_next.last().copied().or(current);
        let index = after.and_then(|id| self.index(id)).map_or(0, |i| i + 1);
        let ids: Vec<_> = items
            .into_iter()
            .enumerate()
            .map(|(offset, item)| self.insert(index + offset, item))
            .collect();
        self.play_next.extend(ids.iter().copied());
        ids
    }

    pub(crate) fn move_track(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.len() || to >= self.len() {
            return false;
        }
        let id = self.order.remove(from);
        self.original.retain(|&track| track != id);
        self.insert_in_original(id, self.order.get(to).copied());
        self.order.insert(to, id);
        self.play_next.clear();
        true
    }

    pub(crate) fn remove(&mut self, id: TrackId) -> Option<Option<TrackId>> {
        let i = self.index(id)?;
        self.order.remove(i);
        self.original.retain(|&track| track != id);
        self.items.remove(&id);
        self.play_next.retain(|&id_to_play| id_to_play != id);
        Some(
            self.order
                .get(i)
                .copied()
                .or_else(|| (self.repeat == Repeat::All).then(|| self.first()).flatten()),
        )
    }

    pub(crate) fn clear(&mut self) {
        self.order.clear();
        self.original.clear();
        self.items.clear();
        self.play_next.clear();
    }

    pub(crate) fn set_shuffle(&mut self, shuffle: Shuffle, current: Option<TrackId>) -> bool {
        if self.shuffle == shuffle {
            return false;
        }
        self.shuffle = shuffle;
        self.play_next.clear();
        if shuffle == Shuffle::Off {
            self.order.clone_from(&self.original);
            return true;
        }
        let start = current.and_then(|id| self.index(id)).map_or(0, |i| i + 1);
        let upcoming = &mut self.order[start..];
        let mut rng = fastrand::Rng::new();
        rng.shuffle(upcoming);
        if shuffle == Shuffle::AvoidSameArtist {
            spread_artists(upcoming, current, &self.items, &mut rng);
        }
        true
    }
}

fn spread_artists(
    tracks: &mut [TrackId],
    current: Option<TrackId>,
    items: &HashMap<TrackId, QueueItem>,
    rng: &mut fastrand::Rng,
) {
    // Missing artists are independent: unrelated unknown tracks are not one artist.
    let mut by_artist: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for &id in tracks.iter() {
        let artist = items[&id].artist.as_deref().filter(|name| !name.is_empty());
        by_artist.entry(artist.ok_or(id)).or_default().push(id);
    }
    let mut groups: Vec<_> = by_artist.into_iter().collect();
    let length = tracks.len() as f64;
    let mut slots = Vec::with_capacity(groups.len());
    let mut due = BTreeSet::new();
    let mut counts = BTreeSet::new();
    for (group, (_, members)) in groups.iter_mut().enumerate() {
        rng.shuffle(members);
        let interval = length / members.len() as f64;
        let offset = rng.f64() * interval;
        let mut positions: Vec<_> = (0..members.len())
            .map(|index| {
                let jitter = (rng.f64() - 0.5) * interval * 0.2;
                ((offset + index as f64 * interval + jitter).max(0.0) * 1_000_000.0) as u64
            })
            .collect();
        positions.reverse();
        due.insert((*positions.last().expect("nonempty group"), group));
        counts.insert((members.len(), group));
        slots.push(positions);
    }
    let mut previous = current.and_then(|id| {
        let artist = items[&id]
            .artist
            .as_deref()
            .filter(|name| !name.is_empty())?;
        groups
            .iter()
            .position(|(key, _)| key.as_ref().ok() == Some(&artist))
    });
    let mut remaining = tracks.len();
    for target in tracks {
        let &(largest, dominant) = counts.last().expect("unplaced track");
        // If one artist needs every other remaining position, it must go now.
        let forced = largest > remaining / 2 && Some(dominant) != previous;
        let group = if forced {
            dominant
        } else {
            due.iter()
                .find(|(_, group)| Some(*group) != previous)
                .or_else(|| due.first())
                .expect("unplaced track")
                .1
        };
        let position = slots[group].pop().expect("slot for track");
        due.remove(&(position, group));
        let members = &mut groups[group].1;
        counts.remove(&(members.len(), group));
        *target = members.pop().expect("track for slot");
        if let Some(&next) = slots[group].last() {
            due.insert((next, group));
            counts.insert((members.len(), group));
        }
        previous = Some(group);
        remaining -= 1;
    }
}

#[cfg(test)]
mod shuffle_tests {
    use super::*;
    use crate::LocalFile;

    #[test]
    fn balanced_artist_slots_preserve_and_spread_skewed_queues() {
        let mut items = HashMap::new();
        for id in 0..100 {
            let mut item = QueueItem::new(LocalFile::new("metadata-only"));
            item.artist = Some(match id {
                0..40 => "dominant".to_owned(),
                40..55 => "second".to_owned(),
                55..65 => "third".to_owned(),
                65..73 => "fourth".to_owned(),
                73..80 => "fifth".to_owned(),
                _ => format!("singleton-{id}"),
            });
            items.insert(id, item);
        }
        let mut worst_dominant_gap = 0;
        for seed in 0..10_000 {
            let mut tracks: Vec<_> = (0..100).collect();
            spread_artists(
                &mut tracks,
                None,
                &items,
                &mut fastrand::Rng::with_seed(seed),
            );
            let mut sorted = tracks.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..100).collect::<Vec<_>>());
            assert!(
                tracks
                    .windows(2)
                    .all(|pair| items[&pair[0]].artist != items[&pair[1]].artist),
                "seed {seed}"
            );
            let positions: Vec<_> = tracks
                .iter()
                .enumerate()
                .filter_map(|(i, id)| (*id < 40).then_some(i))
                .collect();
            worst_dominant_gap = worst_dominant_gap.max(
                positions
                    .windows(2)
                    .map(|pair| pair[1] - pair[0])
                    .max()
                    .unwrap(),
            );
        }
        eprintln!(
            "10,000 shuffles: zero adjacent artist repeats; dominant artist worst gap {worst_dominant_gap} (ideal 2.5)"
        );
        assert!(worst_dominant_gap <= 10);
    }
}
