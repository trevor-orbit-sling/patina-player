//! Jump uses an indexed exact-title lookup, ranked prefix postings, and a trigram
//! vocabulary for misspellings. No network requests or user-supplied MATCH syntax.
use crate::{
    read::{COLUMNS, item},
    store::is_cjk,
    *,
};
use std::{cmp::Reverse, collections::HashSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct JumpResults {
    pub top_hit: Option<Item>,
    pub artists: Vec<Item>,
    pub albums: Vec<Item>,
    pub tracks: Vec<Item>,
    pub playlists: Vec<Item>,
    pub genres: Vec<Item>,
    pub recent: Vec<Item>,
}
pub(crate) const KINDS: [Kind; 5] = [
    Kind::Artist,
    Kind::Album,
    Kind::Track,
    Kind::Playlist,
    Kind::Genre,
];
#[derive(Clone)]
struct Hit {
    item: Item,
    jumped: Option<i64>,
    exact: bool,
}
impl Hit {
    fn rank(&self) -> (Reverse<bool>, Reverse<Option<i64>>, Reverse<i64>) {
        (
            Reverse(self.exact),
            Reverse(self.jumped),
            Reverse(self.item.play_count),
        )
    }
}
fn hit(r: &rusqlite::Row<'_>) -> rusqlite::Result<Hit> {
    Ok(Hit {
        item: item(r)?,
        jumped: r.get(12)?,
        exact: false,
    })
}
impl Reader {
    // FTS builds merged postings for an unindexed wildcard even if it has only
    // one expansion. Spell small expansions as exact terms, especially for
    // common tokens such as "artist" / "artists". Short prefixes have FTS indexes.
    fn expression(&self, words: &[String]) -> Result<String> {
        let mut next = self.db.prepare_cached(
            "SELECT term FROM vocabulary WHERE term>?1 AND term<?2 ORDER BY term LIMIT 9",
        )?;
        let mut clauses = Vec::new();
        for word in words {
            if word.chars().count() < 3 {
                clauses.push(format!("\"{word}\"*"));
                continue;
            }
            let upper = format!("{word}{}", char::MAX);
            let variants = next
                .query_map(params![word, upper], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if variants.len() == 9 {
                clauses.push(format!("\"{word}\"*"));
                continue;
            }
            let terms = std::iter::once(word)
                .chain(variants.iter())
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>();
            clauses.push(format!("({})", terms.join(" OR ")));
        }
        Ok(clauses.join(" AND "))
    }
    pub fn search(&self, server: &str, query: &str, per_group: u32) -> Result<JumpResults> {
        let _tx = self.db.unchecked_transaction()?;
        let query = fold(query.trim());
        let limit = per_group.min(100) as usize;
        let mut groups = JumpResults::default();
        if limit == 0 {
            return Ok(groups);
        }
        if query.is_empty() {
            groups.recent=self.db.prepare_cached(&format!("SELECT {COLUMNS} FROM items i WHERE i.server=? AND i.jumped IS NOT NULL ORDER BY jumped DESC,rowid DESC LIMIT ?"))?
                .query_map(params![server,limit as i64],item)?.collect::<rusqlite::Result<_>>()?;
            groups.top_hit = groups.recent.first().cloned();
            return Ok(groups);
        }
        let words: Vec<_> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .take(16)
            .map(|w| w.chars().take(128).collect::<String>())
            .collect();
        let prefix = self.expression(&words)?;
        let mut top: Option<Hit> = None;
        self.collect_groups(server, &query, &prefix, limit, &mut groups, &mut top)?;
        if top.is_none()
            && !words.is_empty()
            && let Some(fuzzy) = self.correct(&words)?
        {
            self.collect_groups(server, &query, &fuzzy, limit, &mut groups, &mut top)?;
        }
        groups.top_hit = top.map(|h| h.item);
        Ok(groups)
    }
    fn collect_groups(
        &self,
        server: &str,
        query: &str,
        prefix: &str,
        limit: usize,
        groups: &mut JumpResults,
        top: &mut Option<Hit>,
    ) -> Result<()> {
        for kind in KINDS {
            let mut hits=self.db.prepare_cached(&format!("SELECT {COLUMNS},i.jumped FROM items i WHERE server=? AND kind=? AND folded=? ORDER BY jumped DESC,plays DESC,rowid LIMIT ?"))?
                .query_map(params![server,kind.key(),query,limit as i64],hit)?.collect::<rusqlite::Result<Vec<_>>>()?;
            for h in &mut hits {
                h.exact = true;
            }
            if !prefix.is_empty() && hits.len() < limit {
                let table = format!("words_{}", kind.key());
                // Most libraries have many unplayed items. Rank the sparse history
                // first, then stream unplayed postings in rowid order up to the UI limit.
                let preferred = format!(
                    "SELECT {COLUMNS},i.jumped FROM items i INDEXED BY by_popularity WHERE i.server=?1 AND i.kind=?2 AND (i.jumped IS NOT NULL OR i.plays>0) AND i.folded<>?3 AND EXISTS(SELECT 1 FROM {table} WHERE {table}.rowid=i.rowid AND {table} MATCH ?4) ORDER BY i.jumped DESC,i.plays DESC,i.rowid LIMIT ?5"
                );
                let ordinary = format!(
                    "SELECT {COLUMNS},i.jumped FROM {table} CROSS JOIN items i ON i.rowid={table}.rowid WHERE i.server=?1 AND i.kind=?2 AND i.folded<>?3 AND {table} MATCH ?4 AND i.jumped IS NULL AND i.plays=0 LIMIT ?5"
                );
                for sql in [preferred, ordinary] {
                    if hits.len() == limit {
                        break;
                    }
                    let mut stmt = self.db.prepare_cached(&sql)?;
                    for h in stmt.query_map(
                        params![
                            server,
                            kind.key(),
                            query,
                            prefix,
                            (limit - hits.len()) as i64
                        ],
                        hit,
                    )? {
                        hits.push(h?);
                    }
                }
            }
            if let Some(first) = hits.first()
                && top.as_ref().is_none_or(|best| first.rank() < best.rank())
            {
                *top = Some(first.clone());
            }
            let group = match kind {
                Kind::Artist => &mut groups.artists,
                Kind::Album => &mut groups.albums,
                Kind::Track => &mut groups.tracks,
                Kind::Playlist => &mut groups.playlists,
                Kind::Genre => &mut groups.genres,
            };
            *group = hits.into_iter().map(|h| h.item).collect();
        }
        Ok(())
    }
    fn correct(&self, words: &[String]) -> Result<Option<String>> {
        let mut corrected = Vec::new();
        let mut changed = false;
        for word in words {
            let chars: Vec<_> = word.chars().collect();
            if chars.len() < 3 {
                corrected.push(word.clone());
                continue;
            }
            let grams: HashSet<String> = chars.windows(3).map(|w| w.iter().collect()).collect();
            let matcher = grams
                .into_iter()
                .map(|g| format!("\"{g}\""))
                .collect::<Vec<_>>()
                .join(" OR ");
            let mut stmt = self.db.prepare_cached(
                "SELECT term FROM trigrams WHERE trigrams MATCH ? ORDER BY rank LIMIT 96",
            )?;
            let mut candidates = stmt
                .query_map([matcher], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // A short transposition can destroy every trigram. Indexed exact lookups
            // recover it without a full vocabulary scan.
            if chars.len() <= 8 {
                let mut lookup = self
                    .db
                    .prepare_cached("SELECT term FROM vocabulary WHERE term=?")?;
                use rusqlite::OptionalExtension;
                for i in 1..chars.len() {
                    let mut swap = chars.clone();
                    swap.swap(i - 1, i);
                    if let Some(term) = lookup
                        .query_row([swap.iter().collect::<String>()], |r| r.get(0))
                        .optional()?
                    {
                        candidates.push(term);
                    }
                }
            }
            let best = candidates
                .into_iter()
                .filter_map(|candidate| {
                    let contains = word.chars().any(is_cjk) && candidate.contains(word);
                    let distance = if contains {
                        0
                    } else {
                        strsim::osa_distance(word, &candidate)
                    };
                    (distance <= if chars.len() < 6 { 1 } else { 2 })
                        .then_some((distance, candidate))
                })
                .min();
            let next = best.map(|(_, s)| s).unwrap_or_else(|| word.clone());
            changed |= next != *word;
            corrected.push(next);
        }
        changed.then(|| self.expression(&corrected)).transpose()
    }
}
impl Library {
    /// A monotonically increasing sequence gives stable ordering for rapid keyboard jumps.
    pub fn record_jump(&self, server: &str, kind: Kind, id: &str) -> Result<bool> {
        Ok(self.writer()?.execute("UPDATE items SET jumped=(SELECT coalesce(max(jumped),0)+1 FROM items WHERE server=?1 AND jumped IS NOT NULL) WHERE server=?1 AND kind=?2 AND id=?3",params![server,kind.key(),id])?==1)
    }
}
