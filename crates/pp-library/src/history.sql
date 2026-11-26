-- Adopt the native and Tauri shells' pre-v4 summaries and local star overrides.
CREATE TABLE IF NOT EXISTS patina_track_plays (
 server TEXT NOT NULL, track TEXT NOT NULL, played INTEGER NOT NULL, plays INTEGER NOT NULL,
 PRIMARY KEY(server,track)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS patina_track_favourites (
 server TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE, track TEXT NOT NULL,
 favourite INTEGER NOT NULL, PRIMARY KEY(server,track)
) WITHOUT ROWID;

-- Repeated syncs can observe the same last-played timestamp. Count that instant
-- once, while retaining genuinely distinct local plays within the same second.
CREATE TABLE play_history (
 server TEXT NOT NULL REFERENCES servers ON DELETE CASCADE, track TEXT NOT NULL,
 played INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 1,
 PRIMARY KEY(server,track,played)
) WITHOUT ROWID;
CREATE INDEX history_by_time ON play_history(server,played,track,plays);
CREATE TABLE track_starts (
 server TEXT NOT NULL REFERENCES servers ON DELETE CASCADE, track TEXT NOT NULL,
 PRIMARY KEY(server,track)
) WITHOUT ROWID;
INSERT INTO play_history(server,track,played)
 SELECT p.server,p.track,p.played FROM patina_track_plays p JOIN servers s ON s.id=p.server
 WHERE p.plays>0;
INSERT OR IGNORE INTO play_history(server,track,played)
 SELECT server,id,unixepoch(played) FROM items WHERE kind='track' AND unixepoch(played) IS NOT NULL;
CREATE TABLE for_you_cache (
 server TEXT PRIMARY KEY REFERENCES servers ON DELETE CASCADE, day INTEGER NOT NULL, shelves TEXT NOT NULL
) WITHOUT ROWID;
