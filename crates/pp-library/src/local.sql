-- The historic servers table owns the shared source namespace and its cascades.
ALTER TABLE servers ADD COLUMN source_kind TEXT NOT NULL DEFAULT 'subsonic';
CREATE TABLE local_folders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path BLOB NOT NULL UNIQUE,
    last_scan INTEGER,
    status TEXT NOT NULL DEFAULT ''
);
CREATE TABLE local_files (
    id TEXT PRIMARY KEY,
    folder INTEGER NOT NULL REFERENCES local_folders ON DELETE CASCADE,
    path BLOB NOT NULL UNIQUE,
    mtime INTEGER NOT NULL,
    size INTEGER NOT NULL,
    album TEXT,
    data TEXT,
    embedded INTEGER NOT NULL,
    cover TEXT,
    art_path BLOB
);
CREATE INDEX local_file_album ON local_files(album);
CREATE INDEX local_file_folder ON local_files(folder, path);
CREATE INDEX local_file_cover ON local_files(cover);
CREATE TABLE local_ratings (
    track TEXT PRIMARY KEY,
    rating INTEGER NOT NULL CHECK(rating BETWEEN 1 AND 5)
) WITHOUT ROWID;
