//! One reversible queue edit. The playback worker owns the removed sources,
//! so restoring a duplicate never needs a library lookup or a new public ID.
use super::*;

pub(super) struct QueueEdit {
    pub(super) revision: u64,
    created: Instant,
    removed: Vec<PlaybackEntry>,
    index: usize,
    cleared: bool,
    position: Option<f64>,
    original: Option<Vec<String>>,
    shuffled: bool,
}

impl QueueEdit {
    pub(super) fn expired(&self) -> bool {
        self.created.elapsed() >= Duration::from_secs(12)
    }
}

fn changed() -> Failure {
    Failure::new(
        "queue",
        "The queue changed. Your latest queue has been kept.",
    )
}

impl Playback {
    pub(super) fn edit_queue(&mut self, id: Option<String>, revision: u64) -> Result<(), Failure> {
        if self.order.is_empty() || self.view.queue_revision != revision {
            return Err(changed());
        }
        let engine = self.engine.as_mut().ok_or_else(missing)?;
        let cleared = id.is_none();
        let index = match &id {
            Some(id) => self
                .order
                .iter()
                .position(|row| row == id)
                .ok_or_else(missing)?,
            None => self.view.index.max(0) as usize,
        };
        let original = self.unshuffled.clone();
        let position =
            (cleared || self.view.index == index as i64).then_some(self.view.position_secs);
        let removed = if let Some(id) = id {
            let track = engine.id_for(&id).ok_or_else(missing)?;
            let row = engine.entries.0[&track].clone();
            self.apply(Intent::Remove(id))?;
            vec![row]
        } else {
            // Move the cached source handles instead of copying a whole library.
            let rows = engine
                .audio
                .queue()
                .tracks
                .into_iter()
                .filter_map(|track| engine.entries.0.remove(&track))
                .collect();
            self.apply(Intent::Clear)?;
            rows
        };
        self.undo = Some(QueueEdit {
            revision: revision + 1,
            created: Instant::now(),
            removed,
            index,
            cleared,
            position,
            original,
            shuffled: self.view.shuffle,
        });
        Ok(())
    }

    pub(super) fn undo_queue_edit(&mut self, revision: u64) -> Result<(), Failure> {
        let edit = self.undo.as_ref().ok_or_else(changed)?;
        if revision != self.view.queue_revision
            || revision != edit.revision
            || edit.shuffled != self.view.shuffle
            || edit.expired()
        {
            return Err(changed());
        }
        let engine = self.engine.as_mut().ok_or_else(missing)?;
        let mut edit = self.undo.take().ok_or_else(changed)?;
        self.unshuffled = edit.original;
        if !edit.cleared {
            let row = edit.removed.pop().ok_or_else(missing)?;
            let id = engine.audio.insert(edit.index, row.audio.clone());
            engine.entries.0.insert(id, row);
            // Reinstating an upcoming row must not restart the decoder.
            if edit.position.is_none() {
                return Ok(());
            }
            edit.removed = engine.ordered();
        }
        // Never start sound unexpectedly after a clear or a removed current item.
        engine.audio.set_shuffle(pp_audio::Shuffle::Off);
        engine.restart(edit.removed, edit.index, true);
        self.stopped = false;
        self.remote_status = Status::Paused;
        self.view.position_secs = 0.;
        self.pump();
        if let Some(seconds) = edit.position.filter(|s| *s > 0.) {
            self.seek(seconds)?;
        }
        Ok(())
    }
}

impl crate::QueueApi<'_> {
    /// Remove a single queue row, or clear the queue when no row is supplied.
    /// The returned revision identifies exactly the edit the listener saw.
    pub async fn edit_with_undo(&self, id: Option<String>) -> Result<u64, Failure> {
        let control = &self.0.core.control;
        let revision = control.view.borrow().state.queue_revision;
        control.request(Intent::QueueEdit(id, revision)).await?;
        Ok(revision + 1)
    }

    pub async fn undo_edit(&self, revision: u64) -> Result<(), Failure> {
        self.0
            .core
            .control
            .request(Intent::UndoQueueEdit(revision))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Playback {
        let (audio, _output) = Audio::new(
            pp_audio::AudioSpec {
                channels: 2,
                rate: 48_000,
            },
            BUFFER_FRAMES,
        )
        .unwrap();
        let mut engine = Engine::new(audio, None);
        let entries = ["a", "b", "c"].map(|id| {
            PlaybackEntry::Local(EntryData {
                public: QueueItem {
                    queue_id: id.into(),
                    track: Track {
                        id: "same-recording".into(),
                        title: "Same recording".into(),
                        artist: String::new(),
                        artist_id: String::new(),
                        album: String::new(),
                        album_id: String::new(),
                        cover_id: None,
                        year: None,
                        duration_secs: 4,
                        play_count: 0,
                        track_number: None,
                        disc_number: None,
                        favourite: false,
                        quality: None,
                    },
                },
                audio: pp_audio::QueueItem::new(pp_audio::LocalFile::new(
                    "../pp-audio/tests/fixtures/short-silence.mp3",
                )),
            })
        });
        let order = queue_ids(&entries);
        engine.restart(entries.into(), 1, true);
        Playback {
            engine: Some(engine),
            order,
            view: PlayerState {
                index: 1,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn publish(player: &mut Playback) {
        let dir = tempfile::tempdir().unwrap();
        let settings = crate::settings::Settings::load(dir.path());
        let (state, _) = watch::channel(Snapshot::default());
        let (events, _) = tokio::sync::broadcast::channel(16);
        player.publish(&settings, &events, &state);
    }

    #[test]
    fn restores_exact_duplicate_without_restarting_playback() {
        let mut player = fixture();
        let current = player.engine.as_ref().unwrap().audio.queue().current;
        player
            .apply(Intent::QueueEdit(Some("c".into()), 0))
            .unwrap();
        publish(&mut player);
        assert_eq!(player.order, ["a", "b"]);
        player.apply(Intent::UndoQueueEdit(1)).unwrap();
        publish(&mut player);
        assert_eq!(player.order, ["a", "b", "c"]);
        assert_eq!(
            player.engine.as_ref().unwrap().audio.queue().current,
            current
        );
        assert!(player.apply(Intent::UndoQueueEdit(1)).is_err());
    }

    #[test]
    fn restores_clear_and_current_row_paused_at_original_index() {
        for id in [None, Some("b".into())] {
            let mut player = fixture();
            player.apply(Intent::QueueEdit(id, 0)).unwrap();
            publish(&mut player);
            player.apply(Intent::UndoQueueEdit(1)).unwrap();
            publish(&mut player);
            assert_eq!(player.order, ["a", "b", "c"]);
            assert_eq!(player.view.index, 1);
            assert!(player.engine.as_ref().unwrap().audio.is_paused());
        }
    }

    #[test]
    fn stale_actions_cannot_replace_a_newer_edit() {
        let mut player = fixture();
        player
            .apply(Intent::QueueEdit(Some("c".into()), 0))
            .unwrap();
        publish(&mut player);
        assert!(player.apply(Intent::QueueEdit(None, 0)).is_err());
        player.apply(Intent::QueueEdit(None, 1)).unwrap();
        publish(&mut player);
        assert!(player.apply(Intent::UndoQueueEdit(1)).is_err());
        assert!(player.order.is_empty());
        player.apply(Intent::UndoQueueEdit(2)).unwrap();
        publish(&mut player);
        assert_eq!(player.order, ["a", "b"]);
    }
}
