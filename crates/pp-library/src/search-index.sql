-- Applied once per closed Kind enum value. Keeping postings per group lets a
-- small artist/genre group finish without traversing the 100k track postings.
CREATE VIRTUAL TABLE words_KIND USING fts5(title,artist,album,album_artist,genre,composer,cjk,
 content='items',content_rowid='rowid',tokenize='unicode61 remove_diacritics 2',
 detail=none,columnsize=0,prefix='1 2 3 4');
INSERT INTO words_KIND(rowid,title,artist,album,album_artist,genre,composer,cjk)
 SELECT rowid,title,artist,album,album_artist,genre,composer,cjk FROM items WHERE kind='KIND';
CREATE TRIGGER words_KIND_insert AFTER INSERT ON items WHEN new.kind='KIND' BEGIN
 INSERT INTO words_KIND(rowid,title,artist,album,album_artist,genre,composer,cjk)
 VALUES(new.rowid,new.title,new.artist,new.album,new.album_artist,new.genre,new.composer,new.cjk);
END;
CREATE TRIGGER words_KIND_delete AFTER DELETE ON items WHEN old.kind='KIND' BEGIN
 INSERT INTO words_KIND(words_KIND,rowid,title,artist,album,album_artist,genre,composer,cjk)
 VALUES('delete',old.rowid,old.title,old.artist,old.album,old.album_artist,old.genre,old.composer,old.cjk);
END;
CREATE TRIGGER words_KIND_update AFTER UPDATE OF title,artist,album,album_artist,genre,composer,cjk ON items WHEN new.kind='KIND' BEGIN
 INSERT INTO words_KIND(words_KIND,rowid,title,artist,album,album_artist,genre,composer,cjk)
 VALUES('delete',old.rowid,old.title,old.artist,old.album,old.album_artist,old.genre,old.composer,old.cjk);
 INSERT INTO words_KIND(rowid,title,artist,album,album_artist,genre,composer,cjk)
 VALUES(new.rowid,new.title,new.artist,new.album,new.album_artist,new.genre,new.composer,new.cjk);
END;
