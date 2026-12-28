use lofty::{
    config::WriteOptions,
    tag::{Accessor, Tag, TagExt, TagType},
};
use pp_library::{CancellationToken, Error, Library, local::SOURCE_ID};
use std::fs;

#[test]
fn incrementally_reconciles_local_tracks_without_losing_listening_state() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path().join("music");
    fs::create_dir(&root).unwrap();
    let file = root.join("test.mp3");
    fs::write(
        &file,
        include_bytes!("../../pp-audio/tests/fixtures/short-silence.mp3"),
    )
    .unwrap();
    let tag = |title: &str, album: &str| {
        let mut tags = Tag::new(TagType::Id3v2);
        tags.set_title(title.into());
        tags.set_album(album.into());
        tags.set_artist("Test artist".into());
        tags.save_to_path(&file, WriteOptions::default()).unwrap();
    };
    tag("Unicode 測試", "Original album");
    let library = Library::open(profile.path().join("library.sqlite")).unwrap();
    let folder = library.add_local_folder(&root).unwrap();
    let cancel = CancellationToken::new();
    let scan =
        |paths: &[std::path::PathBuf]| library.scan_local(&folder, paths, &cancel, |_| {}).unwrap();

    assert_eq!(scan(&[]).retagged, 1);
    assert!(!scan(&[]).changed);
    let reader = library.reader().unwrap();
    assert!(reader.servers().unwrap().is_empty());
    let file_id = reader.search(SOURCE_ID, "測試", 5).unwrap().tracks[0]
        .id
        .clone();
    let old = reader.track(SOURCE_ID, &file_id).unwrap().unwrap();
    library.set_local_rating(&file_id, 4).unwrap();
    library.record_play(SOURCE_ID, &file_id).unwrap();

    tag("Updated track name", "Second album");
    // Watchers report paths below the stored folder, which can differ from the given one:
    // macOS and Windows temporary directories contain links or short names.
    assert_eq!(scan(&[folder.path.join("test.mp3")]).retagged, 1);
    let updated = reader.track(SOURCE_ID, &file_id).unwrap().unwrap();
    assert_eq!(updated.title, "Updated track name");
    assert_ne!(old.album_id, updated.album_id);
    assert!(
        reader
            .album(SOURCE_ID, old.album_id.as_deref().unwrap())
            .unwrap()
            .is_none()
    );
    assert_eq!(updated.user_rating, Some(4));
    assert_eq!(reader.local_rating(&file_id).unwrap(), 4);

    cancel.cancel();
    fs::remove_file(&file).unwrap();
    assert!(matches!(
        library.scan_local(&folder, &[], &cancel, |_| {}),
        Err(Error::Cancelled)
    ));
    assert_eq!(reader.counts(SOURCE_ID).unwrap().tracks, 1);
    library.remove_local_folder(folder.id).unwrap();
    assert_eq!(reader.counts(SOURCE_ID).unwrap().tracks, 0);
}
