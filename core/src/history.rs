//! The history store: what each device keeps of every source's notifications, SMS and call log,
//! and the activity record, in `<data_dir>/history.db`.
//!
//! **Engine.** SQLite through `rusqlite` with its bundled build (the C source is compiled with
//! the target's C compiler; no system library is needed on Windows, Linux or Android). One
//! connection behind a mutex; every operation is a short local query. `secure_delete` is on, so
//! deleted rows are overwritten in the file instead of lingering in free pages. Operations go
//! through `Tx`: one at a time (`HistoryStore`'s methods), or many in one transaction
//! (`HistoryStore::batch`), which bulk work (an SMS import, a backfill) needs because every
//! separate write is its own commit and disk sync.
//!
//! **Generic over collections.** Rows belong to a `collection` (`"notifications"`, `"sms"`,
//! `"calls"`) and a `source` device, keyed by a `key` the source chose, carrying the source's
//! per-collection sequence number `seq`, a `group` (the app for notifications, the conversation
//! for SMS), times, a state (active or dismissed), whether it may be kept after dismissal, small
//! clear `flags` (for SMS: unread), and an opaque body. Sequence numbers, sync positions, pending
//! dismissals and the per-group policy are per collection as well, so the backfill protocol
//! (`notifications.rs`, `synced.rs`) carries any collection.
//!
//! **Encryption at rest.** The body (for notifications: title, text and action labels; for SMS:
//! everything but the IDs, times and the unread flag; for calls: number, name, kind, duration)
//! is encrypted with AES-256-GCM under a key derived from the device's secret key:
//! `BLAKE3-derive_key("AxiHub history at rest v1", secret)` gives a master key, and the key of a
//! collection is `BLAKE3-keyed_hash(master, collection)`. Each body has a random 96-bit nonce and
//! is bound to its row by the associated data `collection \0 source \0 key`, so a body cannot be
//! moved to another row unnoticed. Stored clear, because they are needed for filtering, paging
//! and retention: source, key, seq, group id and name (app ID and name; empty for SMS and
//! calls), times, state, the "keep" flag, the flags and the icon hash. The activity record's
//! `detail` is encrypted the same way (collection `"activity"`, bound to device and entry ID);
//! its time, device and kind are clear. A check value in `meta` detects a store written under
//! another secret (a regenerated identity): the store is then emptied, since nothing in it is
//! readable.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Mutex,
};

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, Row, params};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS items (
    collection TEXT NOT NULL,
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    seq INTEGER NOT NULL,
    grp TEXT NOT NULL,
    grp_name TEXT NOT NULL,
    time INTEGER NOT NULL,
    dismissed_at INTEGER,
    active INTEGER NOT NULL,
    keep INTEGER NOT NULL,
    icon TEXT,
    body BLOB,
    PRIMARY KEY (collection, source, key)
);
CREATE INDEX IF NOT EXISTS items_by_seq ON items (collection, source, seq);
CREATE TABLE IF NOT EXISTS sync (
    collection TEXT NOT NULL,
    source TEXT NOT NULL,
    epoch TEXT NOT NULL,
    synced INTEGER NOT NULL,
    PRIMARY KEY (collection, source)
);
CREATE TABLE IF NOT EXISTS pending_dismiss (
    collection TEXT NOT NULL,
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    time INTEGER NOT NULL,
    PRIMARY KEY (collection, source, key)
);
CREATE TABLE IF NOT EXISTS groups (
    collection TEXT NOT NULL,
    grp TEXT NOT NULL,
    name TEXT NOT NULL,
    mode TEXT NOT NULL,
    last_seen INTEGER,
    PRIMARY KEY (collection, grp)
);
CREATE TABLE IF NOT EXISTS policy (
    collection TEXT NOT NULL,
    source TEXT NOT NULL,
    grp TEXT NOT NULL,
    mode TEXT NOT NULL,
    PRIMARY KEY (collection, source, grp)
);
CREATE TABLE IF NOT EXISTS activity (
    id INTEGER PRIMARY KEY,
    time INTEGER NOT NULL,
    device TEXT,
    kind TEXT NOT NULL,
    detail BLOB
);
CREATE INDEX IF NOT EXISTS activity_by_device ON activity (device, id);
";

/// Added in core 0.6.0 (after the `flags` column exists). Older cores ignore both.
const SCHEMA_0_6: &str = "
CREATE INDEX IF NOT EXISTS items_by_time ON items (collection, source, time);
CREATE INDEX IF NOT EXISTS items_by_group_time ON items (collection, source, grp, time);
";

const CHECK_PLAINTEXT: &[u8] = b"axihub history key check";
/// The collection name the activity record's details are encrypted under.
const ACTIVITY: &str = "activity";

/// One stored item. `body` is the decrypted plaintext; `None` for a tombstone (a dismissed or
/// deleted item whose content may not be kept, remembered by the source so offline devices learn
/// of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub source: String,
    pub key: String,
    pub seq: u64,
    pub group: String,
    pub group_name: String,
    pub time: u64,
    pub dismissed_at: Option<u64>,
    pub active: bool,
    pub keep: bool,
    pub icon: Option<String>,
    /// Small clear facts a collection needs in queries (SMS: bit 0 = unread). 0 for notifications.
    pub flags: u64,
    pub body: Option<Vec<u8>>,
}

impl Record {
    /// The time retention is measured from: the dismissal, else the posting.
    pub fn last_time(&self) -> u64 {
        self.dismissed_at.unwrap_or(0).max(self.time)
    }
}

/// A group's mode, as the source decided it (stored as text: `sync`, `no_history`, `off`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupRow {
    pub group: String,
    pub name: String,
    pub mode: String,
    pub last_seen: Option<u64>,
}

/// What `list` returns rows for.
pub(crate) struct ListFilter<'a> {
    pub active_only: bool,
    pub before_seq: Option<u64>,
    pub group: Option<&'a str>,
    pub limit: usize,
}

/// A group's figures (`group_stats`): its newest time, how many items, how many with flag bit 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupStat {
    pub group: String,
    pub last_time: u64,
    pub count: u32,
    pub flagged: u32,
}

/// One activity row with its detail decrypted (`None` if it could not be).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActivityRow {
    pub id: u64,
    pub time: u64,
    pub device: Option<String>,
    pub kind: String,
    pub detail: Option<Vec<u8>>,
}

pub(crate) struct HistoryStore {
    db: Mutex<Connection>,
    master: [u8; 32],
}

/// The store's operations on one connection or transaction (see the module documentation).
pub(crate) struct Tx<'a> {
    conn: &'a Connection,
    master: &'a [u8; 32],
}

/// Derives the master key of the store from the device's secret key.
pub(crate) fn master_key(secret: &[u8; 32]) -> [u8; 32] {
    blake3::derive_key("AxiHub history at rest v1", secret)
}

fn cipher(master: &[u8; 32], collection: &str) -> Aes256Gcm {
    let key = blake3::keyed_hash(master, collection.as_bytes());
    Aes256Gcm::new_from_slice(key.as_bytes()).expect("32-byte key")
}

fn aad(collection: &str, source: &str, key: &str) -> Vec<u8> {
    [collection.as_bytes(), b"\0", source.as_bytes(), b"\0", key.as_bytes()].concat()
}

/// Encrypts a body: `nonce (12 bytes) || ciphertext and tag`.
pub(crate) fn seal(master: &[u8; 32], collection: &str, source: &str, key: &str, plain: &[u8]) -> Vec<u8> {
    let nonce: [u8; 12] = rand::random();
    let ct = cipher(master, collection)
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &aad(collection, source, key) })
        .expect("AES-GCM encryption does not fail for in-memory buffers");
    [nonce.as_slice(), &ct].concat()
}

pub(crate) fn open(master: &[u8; 32], collection: &str, source: &str, key: &str, sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < 12 + 16 {
        bail!("sealed body too short");
    }
    let (nonce, ct) = sealed.split_at(12);
    cipher(master, collection)
        .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: &aad(collection, source, key) })
        .map_err(|_| anyhow!("the stored body cannot be decrypted"))
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

const COLUMNS: &str = "source, key, seq, grp, grp_name, time, dismissed_at, active, keep, icon, flags, body";

fn row_to_record(r: &Row<'_>) -> rusqlite::Result<(Record, Option<Vec<u8>>)> {
    let rec = Record {
        source: r.get(0)?,
        key: r.get(1)?,
        seq: to_u64(r.get(2)?),
        group: r.get(3)?,
        group_name: r.get(4)?,
        time: to_u64(r.get(5)?),
        dismissed_at: r.get::<_, Option<i64>>(6)?.map(to_u64),
        active: r.get::<_, i64>(7)? != 0,
        keep: r.get::<_, i64>(8)? != 0,
        icon: r.get(9)?,
        flags: to_u64(r.get(10)?),
        body: None,
    };
    Ok((rec, r.get(11)?))
}

fn group_row(r: &Row<'_>) -> rusqlite::Result<GroupRow> {
    Ok(GroupRow { group: r.get(0)?, name: r.get(1)?, mode: r.get(2)?, last_seen: r.get::<_, Option<i64>>(3)?.map(to_u64) })
}

impl HistoryStore {
    /// Opens (or creates) the store. Returns whether an unreadable store was emptied.
    pub fn open(path: &Path, secret: &[u8; 32]) -> Result<(Self, bool)> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        Self::with_connection(conn, secret)
    }

    #[cfg(test)]
    pub fn in_memory(secret: &[u8; 32]) -> Self {
        Self::with_connection(Connection::open_in_memory().unwrap(), secret).unwrap().0
    }

    fn with_connection(conn: Connection, secret: &[u8; 32]) -> Result<(Self, bool)> {
        conn.execute_batch("PRAGMA secure_delete = ON; PRAGMA foreign_keys = OFF;")?;
        conn.execute_batch(SCHEMA)?;
        // 0.6.0: the clear flags column. A store written by an older core lacks it; the default
        // keeps older cores, which name their columns, working on the same file.
        let has_flags: bool =
            conn.query_row("SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'flags'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_flags {
            conn.execute_batch("ALTER TABLE items ADD COLUMN flags INTEGER NOT NULL DEFAULT 0;")?;
        }
        conn.execute_batch(SCHEMA_0_6)?;
        let store = HistoryStore { db: Mutex::new(conn), master: master_key(secret) };
        let wiped = store.check_key()?;
        Ok((store, wiped))
    }

    /// Runs `f` on the store outside a transaction (each write commits on its own).
    pub fn one<R>(&self, f: impl FnOnce(&Tx<'_>) -> R) -> R {
        let db = self.db.lock().unwrap();
        f(&Tx { conn: &db, master: &self.master })
    }

    /// Runs `f` in one transaction: everything it wrote is committed together when it returns
    /// `Ok`, and nothing when it fails. Holds the store for the whole call; keep `f` short.
    pub fn batch<R>(&self, f: impl FnOnce(&Tx<'_>) -> Result<R>) -> Result<R> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let r = f(&Tx { conn: &tx, master: &self.master })?;
        tx.commit()?;
        Ok(r)
    }

    /// Verifies the store was written under this secret; empties it if not.
    fn check_key(&self) -> Result<bool> {
        let check = self.meta_get("key_check")?;
        let ok = match &check {
            Some(hex) => data_encoding::HEXLOWER
                .decode(hex.as_bytes())
                .ok()
                .and_then(|b| open(&self.master, "meta", "", "key_check", &b).ok())
                .is_some_and(|p| p == CHECK_PLAINTEXT),
            None => true,
        };
        let mut wiped = false;
        if !ok {
            let db = self.db.lock().unwrap();
            db.execute_batch(
                "DELETE FROM items; DELETE FROM sync; DELETE FROM pending_dismiss; DELETE FROM policy; DELETE FROM meta;
                 DELETE FROM activity;",
            )?;
            wiped = true;
        }
        if check.is_none() || !ok {
            let sealed = seal(&self.master, "meta", "", "key_check", CHECK_PLAINTEXT);
            self.meta_set("key_check", &data_encoding::HEXLOWER.encode(&sealed))?;
        }
        Ok(wiped)
    }

    pub fn meta_get(&self, k: &str) -> Result<Option<String>> {
        self.one(|t| t.meta_get(k))
    }

    pub fn meta_set(&self, k: &str, v: &str) -> Result<()> {
        self.one(|t| t.meta_set(k, v))
    }

    pub fn own_epoch(&self, collection: &str) -> Result<String> {
        self.one(|t| t.own_epoch(collection))
    }

    pub fn own_head(&self, collection: &str) -> Result<u64> {
        self.one(|t| t.own_head(collection))
    }

    pub fn next_seq(&self, collection: &str) -> Result<u64> {
        self.one(|t| t.next_seq(collection))
    }

    pub fn get(&self, collection: &str, source: &str, key: &str) -> Result<Option<Record>> {
        self.one(|t| t.get(collection, source, key))
    }

    pub fn put(&self, collection: &str, rec: &Record) -> Result<()> {
        self.one(|t| t.put(collection, rec))
    }

    pub fn delete(&self, collection: &str, source: &str, key: &str) -> Result<bool> {
        self.one(|t| t.delete(collection, source, key))
    }

    pub fn list(&self, collection: &str, source: &str, f: &ListFilter<'_>, keep: impl Fn(&Record) -> bool) -> Result<Vec<Record>> {
        self.one(|t| t.list(collection, source, f, keep))
    }

    pub fn since(&self, collection: &str, source: &str, since: u64, not_before: u64) -> Result<Vec<Record>> {
        self.one(|t| t.since(collection, source, since, not_before))
    }

    pub fn sources(&self, collection: &str) -> Result<Vec<String>> {
        self.one(|t| t.sources(collection))
    }

    pub fn stored_groups(&self, collection: &str, source: &str) -> Result<Vec<(String, String, u32)>> {
        self.one(|t| t.stored_groups(collection, source))
    }

    pub fn source_with_icon(&self, collection: &str, icon: &str) -> Result<Vec<String>> {
        self.one(|t| t.source_with_icon(collection, icon))
    }

    pub fn prune(&self, collection: &str, cutoff: u64, active_cutoff: u64) -> Result<Vec<String>> {
        self.one(|t| t.prune(collection, cutoff, active_cutoff))
    }

    pub fn clear_dismissed(&self, collection: &str, source: &str, group: Option<&str>, tombstone: bool) -> Result<usize> {
        self.one(|t| t.clear_dismissed(collection, source, group, tombstone))
    }

    pub fn group_items(&self, collection: &str, source: &str, group: &str) -> Result<Vec<Record>> {
        self.one(|t| t.group_items(collection, source, group))
    }

    pub fn delete_source(&self, collection: &str, source: &str) -> Result<usize> {
        self.one(|t| t.delete_source(collection, source))
    }

    pub fn sync_state(&self, collection: &str, source: &str) -> Result<Option<(String, u64)>> {
        self.one(|t| t.sync_state(collection, source))
    }

    pub fn set_sync_state(&self, collection: &str, source: &str, epoch: &str, synced: u64) -> Result<()> {
        self.one(|t| t.set_sync_state(collection, source, epoch, synced))
    }

    pub fn add_pending(&self, collection: &str, source: &str, key: &str, time: u64) -> Result<()> {
        self.one(|t| t.add_pending(collection, source, key, time))
    }

    pub fn pending(&self, collection: &str, source: &str) -> Result<Vec<(String, u64)>> {
        self.one(|t| t.pending(collection, source))
    }

    pub fn pending_time(&self, collection: &str, source: &str, key: &str) -> Result<Option<u64>> {
        self.one(|t| t.pending_time(collection, source, key))
    }

    pub fn remove_pending(&self, collection: &str, source: &str, key: &str) -> Result<()> {
        self.one(|t| t.remove_pending(collection, source, key))
    }

    pub fn group(&self, collection: &str, group: &str) -> Result<Option<GroupRow>> {
        self.one(|t| t.group(collection, group))
    }

    pub fn groups(&self, collection: &str) -> Result<Vec<GroupRow>> {
        self.one(|t| t.groups(collection))
    }

    pub fn touch_group(&self, collection: &str, group: &str, name: &str, seen: u64, default_mode: &str) -> Result<()> {
        self.one(|t| t.touch_group(collection, group, name, seen, default_mode))
    }

    pub fn set_group_mode(&self, collection: &str, group: &str, mode: &str) -> Result<()> {
        self.one(|t| t.set_group_mode(collection, group, mode))
    }

    /// Replaces what a source said about its groups (only groups not in `sync` are listed).
    pub fn set_policy(&self, collection: &str, source: &str, modes: &BTreeMap<String, String>) -> Result<()> {
        self.batch(|t| {
            t.conn.execute("DELETE FROM policy WHERE collection = ?1 AND source = ?2", params![collection, source])?;
            for (g, m) in modes {
                t.conn.execute(
                    "INSERT INTO policy (collection, source, grp, mode) VALUES (?1, ?2, ?3, ?4)",
                    params![collection, source, g, m],
                )?;
            }
            Ok(())
        })
    }

    pub fn policy(&self, collection: &str, source: &str) -> Result<HashMap<String, String>> {
        self.one(|t| t.policy(collection, source))
    }

    /// Raw rows for tests: whether any stored byte sequence (item bodies, activity details)
    /// contains `needle`.
    #[cfg(test)]
    pub fn raw_contains(&self, needle: &[u8]) -> bool {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare("SELECT body FROM items UNION ALL SELECT detail FROM activity").unwrap();
        let bodies: Vec<Option<Vec<u8>>> = stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        bodies.into_iter().flatten().any(|b| b.windows(needle.len()).any(|w| w == needle))
    }
}

impl Tx<'_> {
    pub fn meta_get(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT v FROM meta WHERE k = ?1", params![k], |r| r.get(0)).optional()?)
    }

    pub fn meta_set(&self, k: &str, v: &str) -> Result<()> {
        self.conn
            .execute("INSERT INTO meta (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, v])?;
        Ok(())
    }

    /// This device's epoch for a collection: a random ID made when its history of that
    /// collection began. Another device that remembers a different epoch starts over.
    pub fn own_epoch(&self, collection: &str) -> Result<String> {
        let k = format!("epoch:{collection}");
        if let Some(e) = self.meta_get(&k)? {
            return Ok(e);
        }
        let e = data_encoding::HEXLOWER.encode(&rand::random::<[u8; 8]>());
        self.meta_set(&k, &e)?;
        Ok(e)
    }

    /// The last sequence number this device gave out as a source.
    pub fn own_head(&self, collection: &str) -> Result<u64> {
        Ok(self.meta_get(&format!("seq:{collection}"))?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// Gives out the next sequence number (persisted before it is used).
    pub fn next_seq(&self, collection: &str) -> Result<u64> {
        let next = self.own_head(collection)? + 1;
        self.meta_set(&format!("seq:{collection}"), &next.to_string())?;
        Ok(next)
    }

    fn decrypt(&self, collection: &str, mut rec: Record, sealed: Option<Vec<u8>>) -> Record {
        rec.body = sealed.and_then(|s| open(self.master, collection, &rec.source, &rec.key, &s).ok());
        rec
    }

    /// Runs a query returning item rows and decrypts them.
    fn records(&self, collection: &str, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Record>> {
        let rows: Vec<(Record, Option<Vec<u8>>)> = {
            let mut stmt = self.conn.prepare(sql)?;
            let it = stmt.query_map(args, row_to_record)?;
            it.collect::<rusqlite::Result<_>>()?
        };
        Ok(rows.into_iter().map(|(rec, sealed)| self.decrypt(collection, rec, sealed)).collect())
    }

    pub fn get(&self, collection: &str, source: &str, key: &str) -> Result<Option<Record>> {
        let row = self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM items WHERE collection = ?1 AND source = ?2 AND key = ?3"),
                params![collection, source, key],
                row_to_record,
            )
            .optional()?;
        Ok(row.map(|(rec, sealed)| self.decrypt(collection, rec, sealed)))
    }

    /// The stored `seq` of an item, without reading its body.
    pub fn seq_of(&self, collection: &str, source: &str, key: &str) -> Result<Option<u64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT seq FROM items WHERE collection = ?1 AND source = ?2 AND key = ?3",
                params![collection, source, key],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64))
    }

    /// Inserts or replaces an item. The body is encrypted here.
    pub fn put(&self, collection: &str, rec: &Record) -> Result<()> {
        let sealed = rec.body.as_ref().map(|b| seal(self.master, collection, &rec.source, &rec.key, b));
        self.conn.execute(
            "INSERT INTO items (collection, source, key, seq, grp, grp_name, time, dismissed_at, active, keep, icon, flags, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(collection, source, key) DO UPDATE SET
               seq = excluded.seq, grp = excluded.grp, grp_name = excluded.grp_name, time = excluded.time,
               dismissed_at = excluded.dismissed_at, active = excluded.active, keep = excluded.keep,
               icon = excluded.icon, flags = excluded.flags, body = excluded.body",
            params![
                collection,
                rec.source,
                rec.key,
                to_i64(rec.seq),
                rec.group,
                rec.group_name,
                to_i64(rec.time),
                rec.dismissed_at.map(to_i64),
                rec.active as i64,
                rec.keep as i64,
                rec.icon,
                to_i64(rec.flags),
                sealed
            ],
        )?;
        Ok(())
    }

    pub fn delete(&self, collection: &str, source: &str, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM items WHERE collection = ?1 AND source = ?2 AND key = ?3", params![collection, source, key])?
            > 0)
    }

    /// Items of one source, newest (highest seq) first, without tombstones, that pass `keep`
    /// (applied after decryption, for text search), at most `f.limit` of them.
    pub fn list(&self, collection: &str, source: &str, f: &ListFilter<'_>, keep: impl Fn(&Record) -> bool) -> Result<Vec<Record>> {
        let mut sql = format!("SELECT {COLUMNS} FROM items WHERE collection = ?1 AND source = ?2 AND body IS NOT NULL AND seq < ?3");
        if f.active_only {
            sql.push_str(" AND active = 1");
        }
        if f.group.is_some() {
            sql.push_str(" AND grp = ?4");
        }
        sql.push_str(" ORDER BY seq DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let before = to_i64(f.before_seq.unwrap_or(u64::MAX));
        let mut rows = match f.group {
            Some(g) => stmt.query(params![collection, source, before, g])?,
            None => stmt.query(params![collection, source, before])?,
        };
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let (rec, sealed) = row_to_record(r)?;
            let rec = self.decrypt(collection, rec, sealed);
            if rec.body.is_some() && keep(&rec) {
                out.push(rec);
                if out.len() >= f.limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Items of one source (of one group, if given), newest (by time, then key) first, without
    /// tombstones, strictly before the cursor `(time, key)`, that pass `keep` (after
    /// decryption), at most `limit`. The order of a conversation or a call log, which `seq` is
    /// not: a message marked read gets a new `seq` but keeps its place.
    pub fn by_time(
        &self,
        collection: &str,
        source: &str,
        group: Option<&str>,
        before: Option<(u64, &str)>,
        limit: usize,
        mut keep: impl FnMut(&Record) -> bool,
    ) -> Result<Vec<Record>> {
        let mut sql = format!(
            "SELECT {COLUMNS} FROM items WHERE collection = ?1 AND source = ?2 AND body IS NOT NULL
             AND (time < ?3 OR (time = ?3 AND key < ?4))"
        );
        if group.is_some() {
            sql.push_str(" AND grp = ?5");
        }
        sql.push_str(" ORDER BY time DESC, key DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let (bt, bk) = before.unwrap_or((u64::MAX, ""));
        // Without a cursor every key qualifies at the newest time: compare with a key above all.
        let bk = if before.is_none() { "\u{10FFFF}" } else { bk };
        let mut rows = match group {
            Some(g) => stmt.query(params![collection, source, to_i64(bt), bk, g])?,
            None => stmt.query(params![collection, source, to_i64(bt), bk])?,
        };
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            if out.len() >= limit {
                break;
            }
            let (rec, sealed) = row_to_record(r)?;
            let rec = self.decrypt(collection, rec, sealed);
            if rec.body.is_some() && keep(&rec) {
                out.push(rec);
            }
        }
        Ok(out)
    }

    /// The groups of one source (tombstones excluded), newest last item first, strictly before
    /// the cursor `(last time, group)`, at most `limit`, with their figures.
    pub fn group_stats(&self, collection: &str, source: &str, before: Option<(u64, &str)>, limit: usize) -> Result<Vec<GroupStat>> {
        let (bt, bg) = before.unwrap_or((u64::MAX, ""));
        let bg = if before.is_none() { "\u{10FFFF}" } else { bg };
        let mut stmt = self.conn.prepare(
            "SELECT grp, MAX(time) AS last, COUNT(*), SUM(flags & 1) FROM items
             WHERE collection = ?1 AND source = ?2 AND body IS NOT NULL GROUP BY grp
             HAVING last < ?3 OR (last = ?3 AND grp < ?4) ORDER BY last DESC, grp DESC LIMIT ?5",
        )?;
        let out = stmt
            .query_map(params![collection, source, to_i64(bt), bg, limit as i64], |r| {
                Ok(GroupStat {
                    group: r.get(0)?,
                    last_time: to_u64(r.get(1)?),
                    count: r.get::<_, i64>(2)? as u32,
                    flagged: r.get::<_, Option<i64>>(3)?.unwrap_or(0) as u32,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    /// Items (tombstones included) of one source with `seq > since` that changed at or after
    /// `not_before`, oldest first: what a backfill sends.
    pub fn since(&self, collection: &str, source: &str, since: u64, not_before: u64) -> Result<Vec<Record>> {
        self.records(
            collection,
            &format!(
                "SELECT {COLUMNS} FROM items WHERE collection = ?1 AND source = ?2 AND seq > ?3
                 AND MAX(time, COALESCE(dismissed_at, 0)) >= ?4 ORDER BY seq ASC"
            ),
            params![collection, source, to_i64(since), to_i64(not_before)],
        )
    }

    /// The sources that have items in a collection.
    pub fn sources(&self, collection: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT source FROM items WHERE collection = ?1")?;
        let out = stmt.query_map(params![collection], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    /// The groups present in a source's stored items (tombstones excluded): id, the newest
    /// name, and how many items.
    pub fn stored_groups(&self, collection: &str, source: &str) -> Result<Vec<(String, String, u32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT grp, (SELECT i2.grp_name FROM items i2 WHERE i2.collection = i.collection AND i2.source = i.source
                          AND i2.grp = i.grp ORDER BY i2.seq DESC LIMIT 1), COUNT(*)
             FROM items i WHERE collection = ?1 AND source = ?2 AND body IS NOT NULL GROUP BY grp ORDER BY 2, 1",
        )?;
        let out = stmt
            .query_map(params![collection, source], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u32)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    /// A source with an item that uses this icon (to fetch the icon from).
    pub fn source_with_icon(&self, collection: &str, icon: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT source FROM items WHERE collection = ?1 AND icon = ?2")?;
        let out = stmt.query_map(params![collection, icon], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    /// Deletes dismissed items whose last change (posting or dismissal) is before `cutoff`,
    /// active items posted before `active_cutoff` (their source never reported the end), and
    /// pending dismissals older than `cutoff`. Returns the sources that lost items.
    pub fn prune(&self, collection: &str, cutoff: u64, active_cutoff: u64) -> Result<Vec<String>> {
        const WHERE: &str = "collection = ?1 AND ((active = 0 AND MAX(time, COALESCE(dismissed_at, 0)) < ?2) OR (active = 1 AND time < ?3))";
        let mut stmt = self.conn.prepare(&format!("SELECT DISTINCT source FROM items WHERE {WHERE}"))?;
        let args = params![collection, to_i64(cutoff), to_i64(active_cutoff)];
        let sources: Vec<String> = stmt.query_map(args, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        self.conn.execute(&format!("DELETE FROM items WHERE {WHERE}"), args)?;
        self.conn
            .execute("DELETE FROM pending_dismiss WHERE collection = ?1 AND time < ?2", params![collection, to_i64(cutoff)])?;
        Ok(sources)
    }

    /// Deletes the items (tombstones included) of every source except `keep_source` whose time
    /// is before `cutoff`: a sink's own retention for SMS and calls. Returns the sources that lost
    /// items.
    pub fn prune_older(&self, collection: &str, keep_source: &str, cutoff: u64) -> Result<Vec<String>> {
        const WHERE: &str = "collection = ?1 AND source <> ?2 AND time < ?3";
        let mut stmt = self.conn.prepare(&format!("SELECT DISTINCT source FROM items WHERE {WHERE}"))?;
        let args = params![collection, keep_source, to_i64(cutoff)];
        let sources: Vec<String> = stmt.query_map(args, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        self.conn.execute(&format!("DELETE FROM items WHERE {WHERE}"), args)?;
        Ok(sources)
    }

    /// Deletes a source's tombstones whose deletion (`dismissed_at`) is before `cutoff`.
    pub fn prune_tombstones(&self, collection: &str, source: &str, cutoff: u64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM items WHERE collection = ?1 AND source = ?2 AND body IS NULL AND COALESCE(dismissed_at, time) < ?3",
            params![collection, source, to_i64(cutoff)],
        )?)
    }

    /// Removes the dismissed items of a source. `tombstone` keeps each row without its body (the
    /// source does this with its own items, so devices that were away still learn of the
    /// dismissal); otherwise the rows are deleted. Returns how many items lost their content.
    pub fn clear_dismissed(&self, collection: &str, source: &str, group: Option<&str>, tombstone: bool) -> Result<usize> {
        let (sql, n) = match (tombstone, group) {
            (true, None) => ("UPDATE items SET body = NULL, icon = NULL WHERE collection = ?1 AND source = ?2 AND active = 0 AND body IS NOT NULL", 2),
            (true, Some(_)) => ("UPDATE items SET body = NULL, icon = NULL WHERE collection = ?1 AND source = ?2 AND active = 0 AND body IS NOT NULL AND grp = ?3", 3),
            (false, None) => ("DELETE FROM items WHERE collection = ?1 AND source = ?2 AND active = 0", 2),
            (false, Some(_)) => ("DELETE FROM items WHERE collection = ?1 AND source = ?2 AND active = 0 AND grp = ?3", 3),
        };
        let changed = if n == 3 {
            self.conn.execute(sql, params![collection, source, group.unwrap_or_default()])?
        } else {
            self.conn.execute(sql, params![collection, source])?
        };
        Ok(changed)
    }

    /// All items of a group from a source (active ones included).
    pub fn group_items(&self, collection: &str, source: &str, group: &str) -> Result<Vec<Record>> {
        self.records(
            collection,
            &format!("SELECT {COLUMNS} FROM items WHERE collection = ?1 AND source = ?2 AND grp = ?3"),
            params![collection, source, group],
        )
    }

    /// Deletes every item of a source and its sync position (an epoch change: the source started
    /// its history over; or this device's copy is cleared).
    pub fn delete_source(&self, collection: &str, source: &str) -> Result<usize> {
        self.conn.execute("DELETE FROM sync WHERE collection = ?1 AND source = ?2", params![collection, source])?;
        Ok(self.conn.execute("DELETE FROM items WHERE collection = ?1 AND source = ?2", params![collection, source])?)
    }

    // ---------- sync positions (this device as a sink) ----------

    /// The epoch and highest contiguous sequence number held for a source.
    pub fn sync_state(&self, collection: &str, source: &str) -> Result<Option<(String, u64)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT epoch, synced FROM sync WHERE collection = ?1 AND source = ?2",
                params![collection, source],
                |r| Ok((r.get::<_, String>(0)?, to_u64(r.get(1)?))),
            )
            .optional()?)
    }

    pub fn set_sync_state(&self, collection: &str, source: &str, epoch: &str, synced: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync (collection, source, epoch, synced) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(collection, source) DO UPDATE SET epoch = excluded.epoch, synced = excluded.synced",
            params![collection, source, epoch, to_i64(synced)],
        )?;
        Ok(())
    }

    // ---------- pending dismissals (this device as a sink, source offline) ----------

    pub fn add_pending(&self, collection: &str, source: &str, key: &str, time: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO pending_dismiss (collection, source, key, time) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(collection, source, key) DO UPDATE SET time = excluded.time",
            params![collection, source, key, to_i64(time)],
        )?;
        Ok(())
    }

    /// Pending dismissals for a source: key and time.
    pub fn pending(&self, collection: &str, source: &str) -> Result<Vec<(String, u64)>> {
        let mut stmt =
            self.conn.prepare("SELECT key, time FROM pending_dismiss WHERE collection = ?1 AND source = ?2 ORDER BY time")?;
        let out = stmt
            .query_map(params![collection, source], |r| Ok((r.get::<_, String>(0)?, to_u64(r.get(1)?))))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    pub fn pending_time(&self, collection: &str, source: &str, key: &str) -> Result<Option<u64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT time FROM pending_dismiss WHERE collection = ?1 AND source = ?2 AND key = ?3",
                params![collection, source, key],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64))
    }

    pub fn remove_pending(&self, collection: &str, source: &str, key: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM pending_dismiss WHERE collection = ?1 AND source = ?2 AND key = ?3",
            params![collection, source, key],
        )?;
        Ok(())
    }

    // ---------- groups and their modes (this device as a source) ----------

    pub fn group(&self, collection: &str, group: &str) -> Result<Option<GroupRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT grp, name, mode, last_seen FROM groups WHERE collection = ?1 AND grp = ?2",
                params![collection, group],
                group_row,
            )
            .optional()?)
    }

    pub fn groups(&self, collection: &str) -> Result<Vec<GroupRow>> {
        let mut stmt = self.conn.prepare("SELECT grp, name, mode, last_seen FROM groups WHERE collection = ?1 ORDER BY name, grp")?;
        let out = stmt.query_map(params![collection], group_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    /// Records that a group was seen (name, time), creating it with `default_mode`.
    pub fn touch_group(&self, collection: &str, group: &str, name: &str, seen: u64, default_mode: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO groups (collection, grp, name, mode, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(collection, grp) DO UPDATE SET name = excluded.name, last_seen = excluded.last_seen",
            params![collection, group, name, default_mode, to_i64(seen)],
        )?;
        Ok(())
    }

    pub fn set_group_mode(&self, collection: &str, group: &str, mode: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO groups (collection, grp, name, mode, last_seen) VALUES (?1, ?2, ?2, ?3, NULL)
             ON CONFLICT(collection, grp) DO UPDATE SET mode = excluded.mode",
            params![collection, group, mode],
        )?;
        Ok(())
    }

    // ---------- policies received from sources (this device as a sink) ----------

    pub fn policy(&self, collection: &str, source: &str) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT grp, mode FROM policy WHERE collection = ?1 AND source = ?2")?;
        let out = stmt
            .query_map(params![collection, source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    // ---------- the activity record ----------

    /// Appends an activity entry; `detail` is encrypted. Returns its ID (from a counter, so IDs
    /// keep increasing after deletions).
    pub fn activity_add(&self, time: u64, device: Option<&str>, kind: &str, detail: &[u8]) -> Result<u64> {
        let id = self.next_seq(ACTIVITY)?;
        let sealed = seal(self.master, ACTIVITY, device.unwrap_or(""), &id.to_string(), detail);
        self.conn.execute(
            "INSERT INTO activity (id, time, device, kind, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![to_i64(id), to_i64(time), device, kind, sealed],
        )?;
        Ok(id)
    }

    /// Activity entries (of one device, or all), newest first, with an ID below `before_id`.
    pub fn activity_list(&self, device: Option<&str>, before_id: Option<u64>, limit: usize) -> Result<Vec<ActivityRow>> {
        let before = to_i64(before_id.unwrap_or(u64::MAX));
        let sql = if device.is_some() {
            "SELECT id, time, device, kind, detail FROM activity WHERE id < ?1 AND device = ?2 ORDER BY id DESC LIMIT ?3"
        } else {
            "SELECT id, time, device, kind, detail FROM activity WHERE id < ?1 AND (?2 IS NULL) ORDER BY id DESC LIMIT ?3"
        };
        let mut stmt = self.conn.prepare(sql)?;
        // Read with the sealed detail, then decrypt it.
        let rows: Vec<ActivityRow> = stmt
            .query_map(params![before, device, limit as i64], |r| {
                Ok(ActivityRow { id: to_u64(r.get(0)?), time: to_u64(r.get(1)?), device: r.get(2)?, kind: r.get(3)?, detail: r.get(4)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .map(|mut row| {
                let device = row.device.as_deref().unwrap_or("");
                row.detail = row.detail.and_then(|s| open(self.master, ACTIVITY, device, &row.id.to_string(), &s).ok());
                row
            })
            .collect())
    }

    /// Deletes the activity of one device, or all of it. Returns how many entries.
    pub fn activity_clear(&self, device: Option<&str>) -> Result<usize> {
        Ok(match device {
            Some(d) => self.conn.execute("DELETE FROM activity WHERE device = ?1", params![d])?,
            None => self.conn.execute("DELETE FROM activity", [])?,
        })
    }

    /// Deletes activity entries older than `cutoff`.
    pub fn activity_prune(&self, cutoff: u64) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM activity WHERE time < ?1", params![to_i64(cutoff)])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "notifications";

    fn rec(source: &str, key: &str, seq: u64, time: u64, body: &str) -> Record {
        Record {
            source: source.into(),
            key: key.into(),
            seq,
            group: "com.chat".into(),
            group_name: "Chat".into(),
            time,
            dismissed_at: None,
            active: true,
            keep: true,
            icon: None,
            flags: 0,
            body: Some(body.as_bytes().to_vec()),
        }
    }

    #[test]
    fn encryption_round_trip_and_binding() {
        let m = master_key(&[7u8; 32]);
        let sealed = seal(&m, C, "src", "k1", b"Sara: on my way");
        assert!(!sealed.windows(6).any(|w| w == b"on my "), "ciphertext does not contain the text");
        assert_eq!(open(&m, C, "src", "k1", &sealed).unwrap(), b"Sara: on my way");
        // Bound to its row and to the key.
        assert!(open(&m, C, "src", "k2", &sealed).is_err());
        assert!(open(&m, "sms", "src", "k1", &sealed).is_err());
        assert!(open(&master_key(&[8u8; 32]), C, "src", "k1", &sealed).is_err());
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(open(&m, C, "src", "k1", &tampered).is_err());
        // Fresh nonce each time.
        assert_ne!(seal(&m, C, "src", "k1", b"x"), seal(&m, C, "src", "k1", b"x"));
    }

    #[test]
    fn store_keeps_bodies_encrypted_and_lists_newest_first() {
        let s = HistoryStore::in_memory(&[1u8; 32]);
        for i in 1..=5u64 {
            s.put(C, &rec("A", &format!("k{i}"), i, 1000 + i, &format!("secret message {i}"))).unwrap();
        }
        assert!(!s.raw_contains(b"secret message"), "titles and text are not stored in clear");
        let f = |before, limit| ListFilter { active_only: false, before_seq: before, group: None, limit };
        let all = s.list(C, "A", &f(None, 10), |_| true).unwrap();
        assert_eq!(all.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![5, 4, 3, 2, 1]);
        assert_eq!(all[0].body.as_deref(), Some(b"secret message 5".as_slice()));
        // Paging.
        let page = s.list(C, "A", &f(Some(4), 2), |_| true).unwrap();
        assert_eq!(page.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![3, 2]);
        // Search after decryption.
        let hit = s.list(C, "A", &f(None, 10), |r| r.body.as_ref().is_some_and(|b| b.ends_with(b"3"))).unwrap();
        assert_eq!(hit.len(), 1);
        // Group filter and active only.
        let mut other = rec("A", "k9", 9, 2000, "other app");
        other.group = "com.mail".into();
        other.active = false;
        other.dismissed_at = Some(2001);
        s.put(C, &other).unwrap();
        let g = ListFilter { active_only: false, before_seq: None, group: Some("com.mail"), limit: 10 };
        assert_eq!(s.list(C, "A", &g, |_| true).unwrap().len(), 1);
        let act = ListFilter { active_only: true, before_seq: None, group: None, limit: 10 };
        assert_eq!(s.list(C, "A", &act, |_| true).unwrap().len(), 5);
        assert_eq!(
            s.stored_groups(C, "A").unwrap(),
            vec![("com.chat".to_string(), "Chat".to_string(), 5), ("com.mail".to_string(), "Chat".to_string(), 1)]
        );
    }

    #[test]
    fn sequence_numbers_and_backfill_selection() {
        let s = HistoryStore::in_memory(&[2u8; 32]);
        assert_eq!(s.own_head(C).unwrap(), 0);
        assert_eq!(s.next_seq(C).unwrap(), 1);
        assert_eq!(s.next_seq(C).unwrap(), 2);
        assert_eq!(s.next_seq("sms").unwrap(), 1, "each collection counts on its own");
        assert_eq!(s.own_head(C).unwrap(), 2);
        let e = s.own_epoch(C).unwrap();
        assert_eq!(s.own_epoch(C).unwrap(), e);
        assert_eq!(e.len(), 16);

        for i in 1..=6u64 {
            s.put(C, &rec("me", &format!("k{i}"), i, i * 100, "x")).unwrap();
        }
        // A tombstone is part of a backfill.
        let mut t = rec("me", "k7", 7, 700, "");
        t.body = None;
        t.active = false;
        t.keep = false;
        t.dismissed_at = Some(750);
        s.put(C, &t).unwrap();
        let got = s.since(C, "me", 4, 0).unwrap();
        assert_eq!(got.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![5, 6, 7]);
        assert!(got[2].body.is_none());
        // Retention window: nothing older than 600.
        assert_eq!(s.since(C, "me", 0, 600).unwrap().iter().map(|r| r.seq).collect::<Vec<_>>(), vec![6, 7]);
        // Tombstones are not listed.
        let f = ListFilter { active_only: false, before_seq: None, group: None, limit: 100 };
        assert_eq!(s.list(C, "me", &f, |_| true).unwrap().len(), 6);

        s.set_sync_state(C, "A", "ep", 42).unwrap();
        assert_eq!(s.sync_state(C, "A").unwrap(), Some(("ep".into(), 42)));
        assert_eq!(s.sync_state(C, "B").unwrap(), None);
    }

    #[test]
    fn retention_prunes_by_last_change() {
        let s = HistoryStore::in_memory(&[3u8; 32]);
        let mut old = rec("A", "old", 1, 100, "old");
        old.active = false;
        s.put(C, &old).unwrap();
        s.put(C, &rec("A", "still showing", 3, 100, "active, posted early")).unwrap();
        s.put(C, &rec("A", "stale", 4, 10, "active, never ended")).unwrap();
        let mut late = rec("A", "dismissed-late", 2, 100, "posted early, dismissed late");
        late.active = false;
        late.dismissed_at = Some(900);
        s.put(C, &late).unwrap();
        s.put(C, &rec("B", "new", 1, 800, "new")).unwrap();
        s.add_pending(C, "A", "old", 100).unwrap();
        let hit = s.prune(C, 500, 50).unwrap();
        assert_eq!(hit, vec!["A".to_string()]);
        assert!(s.get(C, "A", "old").unwrap().is_none());
        assert!(s.get(C, "A", "still showing").unwrap().is_some(), "active items outlive the retention period");
        assert!(s.get(C, "A", "stale").unwrap().is_none(), "but not three times over");
        assert!(s.get(C, "A", "dismissed-late").unwrap().is_some(), "measured from the dismissal");
        assert!(s.get(C, "B", "new").unwrap().is_some());
        assert!(s.pending(C, "A").unwrap().is_empty());
    }

    #[test]
    fn clearing_tombstones_for_the_source_and_deletes_elsewhere() {
        let s = HistoryStore::in_memory(&[4u8; 32]);
        let mut d = rec("me", "d", 1, 100, "dismissed");
        d.active = false;
        d.dismissed_at = Some(150);
        s.put(C, &d).unwrap();
        s.put(C, &rec("me", "a", 2, 200, "active")).unwrap();
        assert_eq!(s.clear_dismissed(C, "me", None, true).unwrap(), 1);
        let t = s.get(C, "me", "d").unwrap().unwrap();
        assert!(t.body.is_none(), "a tombstone keeps no content");
        assert!(s.get(C, "me", "a").unwrap().unwrap().body.is_some(), "active items stay");
        let mut x = rec("other", "x", 1, 100, "x");
        x.active = false;
        s.put(C, &x).unwrap();
        assert_eq!(s.clear_dismissed(C, "other", None, false).unwrap(), 1);
        assert!(s.get(C, "other", "x").unwrap().is_none());
    }

    #[test]
    fn a_store_from_another_secret_is_emptied() {
        let dir = crate::storage::test_dir("history-key");
        let path = dir.join("history.db");
        {
            let (s, wiped) = HistoryStore::open(&path, &[5u8; 32]).unwrap();
            assert!(!wiped);
            s.put(C, &rec("A", "k", 1, 1, "kept")).unwrap();
            s.batch(|t| t.activity_add(1, Some("A"), "paired", b"{}")).unwrap();
        }
        {
            let (s, wiped) = HistoryStore::open(&path, &[5u8; 32]).unwrap();
            assert!(!wiped);
            assert_eq!(s.get(C, "A", "k").unwrap().unwrap().body.as_deref(), Some(b"kept".as_slice()), "survives a reopen");
        }
        let (s, wiped) = HistoryStore::open(&path, &[6u8; 32]).unwrap();
        assert!(wiped, "a different secret cannot read the store");
        assert!(s.get(C, "A", "k").unwrap().is_none());
        assert!(s.one(|t| t.activity_list(None, None, 10)).unwrap().is_empty(), "the activity record goes too");
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_store_from_an_older_core_gains_the_flags_column() {
        let dir = crate::storage::test_dir("history-migrate");
        let path = dir.join("history.db");
        {
            // The 0.4.0 items table, without `flags`, with one row.
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE items (collection TEXT NOT NULL, source TEXT NOT NULL, key TEXT NOT NULL, seq INTEGER NOT NULL,
                 grp TEXT NOT NULL, grp_name TEXT NOT NULL, time INTEGER NOT NULL, dismissed_at INTEGER, active INTEGER NOT NULL,
                 keep INTEGER NOT NULL, icon TEXT, body BLOB, PRIMARY KEY (collection, source, key));
                 INSERT INTO items VALUES ('notifications', 'A', 'k', 1, 'g', 'G', 5, NULL, 1, 1, NULL, NULL);",
            )
            .unwrap();
        }
        let (s, _) = HistoryStore::open(&path, &[5u8; 32]).unwrap();
        let r = s.get(C, "A", "k").unwrap().unwrap();
        assert_eq!((r.seq, r.flags), (1, 0), "old rows read with flags 0");
        let mut n = rec("A", "n", 2, 6, "new");
        n.flags = 1;
        s.put(C, &n).unwrap();
        assert_eq!(s.get(C, "A", "n").unwrap().unwrap().flags, 1);
        drop(s);
        // An older core's insert, which names its columns, still works on the new file.
        let c = Connection::open(&path).unwrap();
        c.execute(
            "INSERT INTO items (collection, source, key, seq, grp, grp_name, time, dismissed_at, active, keep, icon, body)
             VALUES ('notifications', 'A', 'old', 3, 'g', 'G', 7, NULL, 1, 1, NULL, NULL)",
            [],
        )
        .unwrap();
        drop(c);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn groups_policy_and_pending() {
        let s = HistoryStore::in_memory(&[9u8; 32]);
        s.touch_group(C, "com.chat", "Chat", 10, "sync").unwrap();
        s.set_group_mode(C, "com.bank", "off").unwrap();
        s.touch_group(C, "com.bank", "Bank", 20, "sync").unwrap();
        let g = s.groups(C).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(s.group(C, "com.bank").unwrap().unwrap().mode, "off", "touching keeps the mode");
        assert_eq!(s.group(C, "com.bank").unwrap().unwrap().name, "Bank");
        let mut p = BTreeMap::new();
        p.insert("com.bank".to_string(), "off".to_string());
        s.set_policy(C, "A", &p).unwrap();
        assert_eq!(s.policy(C, "A").unwrap().get("com.bank").map(String::as_str), Some("off"));
        s.add_pending(C, "A", "k", 5).unwrap();
        assert_eq!(s.pending_time(C, "A", "k").unwrap(), Some(5));
        s.remove_pending(C, "A", "k").unwrap();
        assert_eq!(s.pending_time(C, "A", "k").unwrap(), None);
    }

    #[test]
    fn time_order_threads_and_batches() {
        let s = HistoryStore::in_memory(&[10u8; 32]);
        // Two conversations; keys chosen so time order differs from seq and key order.
        s.batch(|t| {
            for (key, seq, grp, time, unread) in
                [("m1", 5, "t1", 100, 0), ("m2", 4, "t1", 300, 1), ("m3", 3, "t2", 200, 1), ("m4", 2, "t2", 200, 0), ("m5", 1, "t1", 50, 0)]
            {
                let mut r = rec("P", key, seq, time, key);
                r.group = grp.into();
                r.flags = unread;
                t.put("sms", &r)?;
            }
            Ok(())
        })
        .unwrap();
        let keys = |v: Vec<Record>| v.into_iter().map(|r| r.key).collect::<Vec<_>>();
        let all = s.one(|t| t.by_time("sms", "P", None, None, 10, |_| true)).unwrap();
        assert_eq!(keys(all), vec!["m2", "m4", "m3", "m1", "m5"], "by time, ties by key, newest first");
        let page = s.one(|t| t.by_time("sms", "P", None, Some((200, "m4")), 2, |_| true)).unwrap();
        assert_eq!(keys(page), vec!["m3", "m1"], "the cursor keeps ties apart");
        let t1 = s.one(|t| t.by_time("sms", "P", Some("t1"), None, 10, |_| true)).unwrap();
        assert_eq!(keys(t1), vec!["m2", "m1", "m5"]);
        let stats = s.one(|t| t.group_stats("sms", "P", None, 10)).unwrap();
        assert_eq!(
            stats,
            vec![
                GroupStat { group: "t1".into(), last_time: 300, count: 3, flagged: 1 },
                GroupStat { group: "t2".into(), last_time: 200, count: 2, flagged: 1 }
            ]
        );
        assert_eq!(s.one(|t| t.group_stats("sms", "P", Some((300, "t1")), 10)).unwrap().len(), 1);
        assert_eq!(s.one(|t| t.seq_of("sms", "P", "m3")).unwrap(), Some(3));
        // A failing batch writes nothing.
        let r: Result<()> = s.batch(|t| {
            t.put("sms", &rec("P", "m9", 9, 9, "x"))?;
            bail!("stop")
        });
        assert!(r.is_err());
        assert!(s.get("sms", "P", "m9").unwrap().is_none());
        // A sink's own retention spares the device's own items.
        s.put("sms", &rec("ME", "own", 1, 10, "own")).unwrap();
        assert_eq!(s.one(|t| t.prune_older("sms", "ME", 150)).unwrap(), vec!["P".to_string()]);
        assert!(s.get("sms", "ME", "own").unwrap().is_some());
        assert_eq!(s.one(|t| t.by_time("sms", "P", None, None, 10, |_| true)).unwrap().len(), 3);
    }

    #[test]
    fn activity_is_encrypted_listed_and_pruned() {
        let s = HistoryStore::in_memory(&[11u8; 32]);
        let a = s.batch(|t| t.activity_add(100, Some("D1"), "sms_sent", br#"{"address":"+15550100"}"#)).unwrap();
        let b = s.batch(|t| t.activity_add(200, None, "connected", b"{}")).unwrap();
        let c = s.batch(|t| t.activity_add(300, Some("D2"), "ring_sent", b"{}")).unwrap();
        assert!(a < b && b < c);
        assert!(!s.raw_contains(b"+15550100"), "details are not stored in clear");
        let all = s.one(|t| t.activity_list(None, None, 10)).unwrap();
        assert_eq!(all.iter().map(|r| r.id).collect::<Vec<_>>(), vec![c, b, a]);
        assert_eq!(all[2].detail.as_deref(), Some(br#"{"address":"+15550100"}"#.as_slice()));
        assert_eq!(s.one(|t| t.activity_list(Some("D1"), None, 10)).unwrap().len(), 1);
        assert_eq!(s.one(|t| t.activity_list(None, Some(c), 1)).unwrap()[0].id, b);
        assert_eq!(s.one(|t| t.activity_prune(150)).unwrap(), 1);
        assert_eq!(s.one(|t| t.activity_clear(Some("D2"))).unwrap(), 1);
        let d = s.batch(|t| t.activity_add(400, None, "x", b"{}")).unwrap();
        assert!(d > c, "IDs keep increasing after deletions");
        assert_eq!(s.one(|t| t.activity_clear(None)).unwrap(), 2);
    }
}
