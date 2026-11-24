CREATE TABLE servers (
 id TEXT PRIMARY KEY, address TEXT NOT NULL, username TEXT NOT NULL,
 info TEXT NOT NULL, options TEXT NOT NULL, index_modified INTEGER, last_sync INTEGER
);
-- All five entity types share an identity namespace for Jump and recent use.
-- The JSON holds the typed server model, with child collections split into rows.
CREATE TABLE items (
 rowid INTEGER PRIMARY KEY, server TEXT NOT NULL REFERENCES servers ON DELETE CASCADE,
 kind TEXT NOT NULL, id TEXT NOT NULL, title TEXT NOT NULL, folded TEXT NOT NULL,
 artist TEXT NOT NULL DEFAULT '', album TEXT NOT NULL DEFAULT '', album_artist TEXT NOT NULL DEFAULT '',
 genre TEXT NOT NULL DEFAULT '', composer TEXT NOT NULL DEFAULT '', cjk TEXT NOT NULL DEFAULT '',
 parent TEXT, cover TEXT, created TEXT, played TEXT, starred TEXT, rating INTEGER,
 plays INTEGER NOT NULL DEFAULT 0, disc INTEGER, number INTEGER, duration INTEGER,
 data TEXT NOT NULL, revision BLOB, jumped INTEGER,
 UNIQUE(server,kind,id)
);
CREATE INDEX by_name ON items(server,kind,folded, id);
CREATE INDEX by_exact ON items(server,kind,folded,jumped DESC,plays DESC,rowid);
CREATE INDEX by_album ON items(server,kind,parent,disc,number);
CREATE INDEX by_created ON items(server,kind,created DESC);
CREATE INDEX by_played ON items(server,kind,played DESC);
CREATE INDEX by_stars ON items(server,kind,starred DESC) WHERE starred IS NOT NULL;
CREATE INDEX by_jumps ON items(server,jumped DESC) WHERE jumped IS NOT NULL;
CREATE INDEX by_popularity ON items(server,kind,jumped DESC,plays DESC,rowid) WHERE jumped IS NOT NULL OR plays>0;
CREATE TABLE credits (
 item INTEGER NOT NULL REFERENCES items(rowid) ON DELETE CASCADE, role TEXT NOT NULL,
 artist_id TEXT NOT NULL, PRIMARY KEY(item,role,artist_id)
) WITHOUT ROWID;
CREATE INDEX artist_members ON credits(artist_id,role,item);
CREATE TABLE item_genres (
 item INTEGER NOT NULL REFERENCES items(rowid) ON DELETE CASCADE,
 genre TEXT NOT NULL, PRIMARY KEY(item,genre)
) WITHOUT ROWID;
CREATE INDEX genre_members ON item_genres(genre,item);
CREATE TABLE playlist_entries (
 playlist INTEGER NOT NULL REFERENCES items(rowid) ON DELETE CASCADE,
 position INTEGER NOT NULL, track_id TEXT NOT NULL, PRIMARY KEY(playlist,position)
) WITHOUT ROWID;
CREATE VIRTUAL TABLE words USING fts5(kind, title, artist, album, album_artist, genre, composer, cjk,
 content='items', content_rowid='rowid', tokenize='unicode61 remove_diacritics 2', prefix='2 3');
CREATE TRIGGER words_insert AFTER INSERT ON items BEGIN
 INSERT INTO words(rowid,kind,title,artist,album,album_artist,genre,composer,cjk)
 VALUES(new.rowid,new.kind,new.title,new.artist,new.album,new.album_artist,new.genre,new.composer,new.cjk);
END;
CREATE TRIGGER words_delete AFTER DELETE ON items BEGIN
 INSERT INTO words(words,rowid,kind,title,artist,album,album_artist,genre,composer,cjk)
 VALUES('delete',old.rowid,old.kind,old.title,old.artist,old.album,old.album_artist,old.genre,old.composer,old.cjk);
END;
CREATE TRIGGER words_update AFTER UPDATE OF title,artist,album,album_artist,genre,composer,cjk ON items BEGIN
 INSERT INTO words(words,rowid,kind,title,artist,album,album_artist,genre,composer,cjk)
 VALUES('delete',old.rowid,old.kind,old.title,old.artist,old.album,old.album_artist,old.genre,old.composer,old.cjk);
 INSERT INTO words(rowid,kind,title,artist,album,album_artist,genre,composer,cjk)
 VALUES(new.rowid,new.kind,new.title,new.artist,new.album,new.album_artist,new.genre,new.composer,new.cjk);
END;
-- Index distinct vocabulary rather than duplicating every common trigram 100k times.
CREATE TABLE vocabulary(term TEXT NOT NULL UNIQUE);
CREATE VIRTUAL TABLE trigrams USING fts5(term,content='vocabulary',content_rowid='rowid',tokenize='trigram');
CREATE TRIGGER trigram_insert AFTER INSERT ON vocabulary BEGIN
 INSERT INTO trigrams(rowid,term) VALUES(new.rowid,new.term);
END;
