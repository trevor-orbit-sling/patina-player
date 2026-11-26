//! Local listening history. Server counts describe a lifetime, while a server's
//! last-played date establishes exactly one dated observation.
use crate::{Library, Result};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryKind {
    OnRepeat,
    Rediscover,
    NeverPlayed,
    LastYear,
    NewUnplayed,
    // N.9 similarity slots: Daily mixes, Because you played X, Artist radios.
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryShelf {
    pub kind: HistoryKind,
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeat_albums: Vec<String>,
}

impl Library {
    pub fn record_start(&self, server: &str, track: &str) -> Result<()> {
        self.writer()?.execute(
            "INSERT OR IGNORE INTO track_starts(server,track) VALUES(?,?)",
            [server, track],
        )?;
        Ok(())
    }

    pub fn record_play(&self, server: &str, track: &str) -> Result<()> {
        let mut db = self.writer()?;
        let tx = db.transaction()?;
        let when: i64 = tx.query_row("SELECT unixepoch()", [], |row| row.get(0))?;
        tx.execute(
            "INSERT INTO patina_track_plays(server,track,played,plays) VALUES(?,?,?,1)
             ON CONFLICT(server,track) DO UPDATE SET played=excluded.played,plays=plays+1",
            params![server, track, when],
        )?;
        tx.execute(
            "INSERT INTO play_history(server,track,played) VALUES(?,?,?)
             ON CONFLICT(server,track,played) DO UPDATE SET plays=plays+1",
            params![server, track, when],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cache ranked membership per account and UTC calendar day, including across restarts.
    pub fn for_you(&self, server: &str, force: bool) -> Result<Vec<HistoryShelf>> {
        let mut db = self.writer()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = tx.query_row("SELECT unixepoch()", [], |row| row.get(0))?;
        let shelves = daily(&tx, server, now, force)?;
        tx.commit()?;
        Ok(shelves)
    }
}

fn daily(db: &Connection, server: &str, now: i64, force: bool) -> Result<Vec<HistoryShelf>> {
    let day = now.div_euclid(86400);
    if !force
        && let Some(json) = db
            .query_row(
                "SELECT shelves FROM for_you_cache WHERE server=? AND day=?",
                params![server, day],
                |r| r.get::<_, String>(0),
            )
            .optional()?
    {
        return Ok(serde_json::from_str(&json)?);
    }
    let mut shelves = Vec::new();
    for kind in [
        HistoryKind::OnRepeat,
        HistoryKind::Rediscover,
        HistoryKind::NeverPlayed,
        HistoryKind::LastYear,
        HistoryKind::NewUnplayed,
    ] {
        let ids = ranked(db, server, now, kind)?;
        if !ids.is_empty() {
            let repeat_albums = if kind == HistoryKind::OnRepeat {
                db.prepare("SELECT t.parent FROM play_history h CROSS JOIN items t
                    ON t.server=h.server AND t.kind='track' AND t.id=h.track
                    JOIN items a ON a.server=t.server AND a.kind='album' AND a.id=t.parent
                    WHERE h.server=?1 AND h.played BETWEEN ?2-30*86400 AND ?2
                    GROUP BY t.parent ORDER BY sum(h.plays) DESC,max(h.played) DESC,t.parent LIMIT 16")?
                    .query_map(params![server,now], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            } else {
                Vec::new()
            };
            shelves.push(HistoryShelf {
                kind,
                ids,
                repeat_albums,
            });
        }
    }
    // Wait for the initial sync before freezing the day's membership.
    db.execute("INSERT INTO for_you_cache SELECT id,?2,?3 FROM servers WHERE id=?1 AND last_sync IS NOT NULL
                ON CONFLICT(server) DO UPDATE SET day=excluded.day,shelves=excluded.shelves",
               params![server,day,serde_json::to_string(&shelves)?])?;
    Ok(shelves)
}

fn ranked(db: &Connection, server: &str, now: i64, kind: HistoryKind) -> Result<Vec<String>> {
    let sql = match kind {
        HistoryKind::OnRepeat | HistoryKind::LastYear => {
            let window = if kind == HistoryKind::OnRepeat {
                "h.played BETWEEN ?2-30*86400 AND ?2"
            } else {
                // Fifteen whole dates. Clamp Feb 29 to Feb 28 in a non-leap year.
                "h.played >= unixepoch(?2,'unixepoch','start of day','-1 year','floor','-7 days')
                 AND h.played < unixepoch(?2,'unixepoch','start of day','-1 year','floor','+8 days')"
            };
            format!("SELECT h.track FROM play_history h CROSS JOIN items i
                     ON i.server=h.server AND i.kind='track' AND i.id=h.track
                     WHERE h.server=?1 AND {window} GROUP BY h.track
                     ORDER BY sum(h.plays) DESC,max(h.played) DESC,h.track LIMIT 6")
        }
        HistoryKind::Rediscover => "WITH listened AS (
            SELECT track,sum(plays) AS total,max(played) AS latest FROM play_history
            WHERE server=?1 GROUP BY track
        ), candidates(track) AS (
            SELECT track FROM listened
            UNION SELECT id FROM items WHERE server=?1 AND kind='track' AND starred IS NOT NULL
            UNION SELECT track FROM patina_track_favourites WHERE server=?1 AND favourite
        ) SELECT i.id FROM candidates CROSS JOIN items i ON i.id=candidates.track
            LEFT JOIN listened h ON h.track=i.id
            LEFT JOIN patina_track_plays p ON p.server=i.server AND p.track=i.id
            LEFT JOIN patina_track_favourites f ON f.server=i.server AND f.track=i.id
            WHERE i.server=?1 AND i.kind='track'
              AND (coalesce(f.favourite,i.starred IS NOT NULL) OR max(coalesce(h.total,0),i.plays+coalesce(p.plays,0))>=3)
              AND coalesce(h.latest, CASE WHEN i.plays=0 THEN unixepoch(coalesce(i.starred,i.created)) END)
                    <= unixepoch(?2,'unixepoch','-3 months','floor')
            ORDER BY coalesce(f.favourite,i.starred IS NOT NULL) DESC,
                     max(coalesce(h.total,0),i.plays+coalesce(p.plays,0)) DESC,i.folded,i.id LIMIT 6".into(),
        HistoryKind::NeverPlayed | HistoryKind::NewUnplayed => {
            let (window, order) = if kind == HistoryKind::NewUnplayed {
                ("AND unixepoch(i.created) BETWEEN ?2-30*86400 AND ?2", "i.created DESC,i.id")
            } else {
                ("", "i.folded,i.id")
            };
            format!("SELECT i.id FROM items i WHERE i.server=?1 AND i.kind='album'
                AND i.plays=0 AND i.played IS NULL {window}
                AND EXISTS (SELECT 1 FROM items t WHERE t.server=i.server AND t.kind='track' AND t.parent=i.id)
                AND NOT EXISTS (SELECT 1 FROM items t WHERE t.server=i.server AND t.kind='track' AND t.parent=i.id AND (
                    t.plays>0 OR t.played IS NOT NULL
                    OR EXISTS (SELECT 1 FROM track_starts s WHERE s.server=t.server AND s.track=t.id)
                    OR EXISTS (SELECT 1 FROM play_history h WHERE h.server=t.server AND h.track=t.id)))
                ORDER BY {order} LIMIT 16")
        }
    };
    let mut stmt = db.prepare(&sql)?;
    stmt.raw_bind_parameter(1, server)?;
    if stmt.parameter_count() == 2 {
        stmt.raw_bind_parameter(2, now)?;
    }
    Ok(stmt
        .raw_query()
        .mapped(|r| r.get(0))
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use HistoryKind::*;

    #[test]
    fn syncing_again_only_imports_new_dated_observations() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let library = Library::open(dir.path().join("mirror")).unwrap();
        let mut db = library.writer().unwrap();
        db.execute(
            "INSERT INTO servers(id,address,username,info,options) VALUES('a','','','','')",
            [],
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        let mut batch = crate::store::Batch::new(&tx, "a");
        for date in ["2026-11-10", "2026-11-10", "2026-11-12"] {
            let album = crate::Album {
                id: "album".into(),
                name: "Album".into(),
                song: vec![crate::Track {
                    id: "song".into(),
                    title: "Song".into(),
                    play_count: Some(50),
                    played: Some(date.into()),
                    ..Default::default()
                }],
                ..Default::default()
            };
            batch.album(album, &[]).unwrap();
        }
        tx.commit().unwrap();
        assert_eq!(
            db.query_row("SELECT sum(plays) FROM play_history", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }

    #[test]
    fn migrated_history_and_daily_shelves() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let path = dir.path().join("library.sqlite");
        // A v3 mirror with aggregate-only local history. Two accounts share IDs.
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch("PRAGMA user_version=3;
          INSERT INTO servers(id,address,username,info,options,last_sync) VALUES
            ('a','','','','',1),('b','','','','',1);
          CREATE TABLE patina_track_plays(server TEXT,track TEXT,played INTEGER,plays INTEGER,
                PRIMARY KEY(server,track)) WITHOUT ROWID;
          INSERT INTO patina_track_plays VALUES('a','repeat',unixepoch('2024-03-19'),27);
          INSERT INTO items(server,kind,id,title,folded,data,parent,plays,played,starred,created) VALUES
            ('a','track','repeat','','','{}','heard',0,NULL,NULL,NULL),
            ('a','track','recent','','','{}','other-album',50,'2024-03-18',NULL,NULL),
            ('a','track','star','','','{}','heard',1,'2023-12-20','yes',NULL),
            ('a','track','old-star','','','{}','heard',0,NULL,'2023-09-01',NULL),
            ('a','track','new-star','','','{}','heard',0,NULL,'2024-03-10',NULL),
            ('a','track','frequent','','','{}','heard',5,'2023-03-13',NULL,NULL),
            ('a','track','edge','','','{}','heard',1,'2023-03-27T23:59:59Z',NULL,NULL),
            ('a','track','outside','','','{}','heard',1,'2023-03-28',NULL,NULL),
            ('a','album','heard','','','{}',NULL,0,NULL,NULL,'2024-03-10'),
            ('a','album','other-album','','','{}',NULL,0,NULL,NULL,'2024-03-10'),
            ('a','album','fresh','Fresh','fresh','{}',NULL,0,NULL,NULL,'2024-03-01'),
            ('a','track','new','','','{}','fresh',0,NULL,NULL,NULL),
            ('a','album','old','Old','old','{}',NULL,0,NULL,NULL,'2020-01-01'),
            ('a','track','oldtrack','','','{}','old',0,NULL,NULL,NULL),
            ('a','album','empty','','','{}',NULL,0,NULL,NULL,NULL),
            ('b','track','new','','','{}','fresh',9,'2024-03-20',NULL,NULL);").unwrap();
        drop(db);
        let lib = Library::open(&path).unwrap();
        let db = lib.writer().unwrap();
        let now = db
            .query_row("SELECT unixepoch('2024-03-20')", [], |r| r.get(0))
            .unwrap();
        db.execute(
            "INSERT INTO play_history VALUES('a','repeat',?1-42,2)",
            [now],
        )
        .unwrap();
        let shelves = daily(&db, "a", now, false).unwrap();
        assert_eq!(
            shelves.iter().map(|s| s.kind).collect::<Vec<_>>(),
            [OnRepeat, Rediscover, NeverPlayed, LastYear, NewUnplayed]
        );
        assert_eq!(shelves[0].repeat_albums, ["heard", "other-album"]);
        assert_eq!(shelves[0].ids, ["repeat", "recent"]);
        assert_eq!(shelves[1].ids, ["star", "old-star", "frequent"]);
        assert_eq!(shelves[2].ids, ["fresh", "old"]);
        assert_eq!(shelves[3].ids, ["edge", "frequent"]);
        assert_eq!(shelves[4].ids, ["fresh"]);
        assert_eq!(daily(&db, "b", now, false).unwrap()[0].ids, ["new"]);
        lib.record_start("a", "new").unwrap();
        assert_eq!(daily(&db, "a", now + 60, false).unwrap(), shelves);
        let next = daily(&db, "a", now + 86400, false).unwrap();
        assert_eq!(next[2].ids, ["old"]);
        assert!(next.iter().all(|s| s.kind != NewUnplayed));
        lib.record_play("a", "oldtrack").unwrap();
        lib.record_play("a", "oldtrack").unwrap();
        assert_eq!(
            db.query_row(
                "SELECT sum(plays) FROM play_history WHERE server='a' AND track='oldtrack'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        assert!(
            daily(&db, "a", now + 86400, true)
                .unwrap()
                .iter()
                .all(|s| s.kind != NeverPlayed)
        );
    }
}
