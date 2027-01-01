//! Queries. Every write that touches more than one table is one transaction.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{DbError, MIGRATIONS, Result, local_day, migrate, unix_now};
use crate::analytics::stats::{Aggregate, SessionStats, TokenKind, Totals};
use crate::core::metrics::{Metrics, Sample};
use crate::session::{Summary, TestConfig};
use crate::training::planner::Plan;

/// A session below this accuracy cannot set a record.
pub const MIN_RANKED_ACCURACY: f64 = 80.0;
pub const MIN_RANKED_SECONDS: f64 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exercise {
    pub id: i64,
    pub collection: String,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub config_key: String,
    pub session_id: i64,
    pub wpm: f64,
    pub accuracy: f64,
    pub achieved_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub day: String,
    pub seconds: f64,
    pub sessions: u32,
}

/// The large parts of a session, loaded only when it is opened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    pub metrics: Metrics,
    pub stats: SessionStats,
    pub series: Vec<Sample>,
    pub histogram: Vec<u32>,
    pub text: Option<String>,
    /// Time in ms, position, event, typed text, physical key.
    pub keystrokes: Option<Vec<Keystroke>>,
}

pub type Keystroke = (u32, u32, crate::core::engine::EventKind, Option<String>, Option<String>);

/// A point of a key or combination trend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrendPoint {
    pub at: i64,
    pub accuracy: f64,
    pub interval_ms: Option<f64>,
    pub attempts: u32,
}

pub struct Repository {
    conn: Connection,
}

fn table(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Char => "char_stats",
        TokenKind::Key => "key_stats",
        TokenKind::Bigram => "bigram_stats",
        TokenKind::Trigram => "trigram_stats",
    }
}

/// Parses a JSON column without copying it first.
fn json<T: serde::de::DeserializeOwned>(row: &rusqlite::Row<'_>, column: usize) -> Result<T> {
    let text = row.get_ref(column)?.as_str().map_err(rusqlite::Error::from)?;
    Ok(serde_json::from_str(text)?)
}

const DERIVED: [&str; 8] = [
    "char_stats",
    "key_stats",
    "bigram_stats",
    "trigram_stats",
    "confusions",
    "error_patterns",
    "personal_records",
    "daily_activity",
];

impl Repository {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // WAL survives a crash of the application; NORMAL may lose the last commit on power loss
        // but never corrupts the file.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(conn)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "cache_size", -4096)?;
        migrate(&mut conn, MIGRATIONS, unix_now())?;
        let repo = Self { conn };
        if repo.profiles()?.is_empty() {
            repo.create_profile("Default")?;
        }
        Ok(repo)
    }

    // Profiles

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut q = self.conn.prepare_cached("SELECT id, name FROM profiles ORDER BY id")?;
        let rows = q.query_map([], |r| Ok(Profile { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_profile(&self, name: &str) -> Result<i64> {
        let name = self.free_name(name, None)?;
        self.conn
            .execute("INSERT INTO profiles (name, created_at) VALUES (?1, ?2)", (name, unix_now()))?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_profile(&self, id: i64, name: &str) -> Result<()> {
        let name = self.free_name(name, Some(id))?;
        self.conn.execute("UPDATE profiles SET name = ?1 WHERE id = ?2", (name, id))?;
        Ok(())
    }

    fn free_name(&self, name: &str, own: Option<i64>) -> Result<String> {
        let name: String = name.trim().chars().take(60).collect();
        if name.is_empty() {
            return Err(DbError::Invalid("A profile needs a name.".into()));
        }
        let taken = self.profiles()?.iter().any(|p| p.name == name && Some(p.id) != own);
        if taken {
            return Err(DbError::Invalid(format!("There is already a profile named {name}.")));
        }
        Ok(name)
    }

    /// Deletes a profile with everything it owns. The last profile cannot be deleted.
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        if self.profiles()?.len() <= 1 {
            return Err(DbError::Invalid("The last profile cannot be deleted.".into()));
        }
        self.conn.execute("DELETE FROM profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    // Sessions

    /// Stores a session and updates every aggregate in one transaction. Ignores `summary.id`.
    pub fn save_session(&mut self, profile: i64, summary: &Summary, detail: &Detail) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let id = insert_session(&tx, profile, summary, detail)?;
        fold_session(&tx, profile, id, summary, &detail.stats)?;
        tx.commit()?;
        Ok(id)
    }

    /// Newest first.
    pub fn sessions(&self, profile: i64) -> Result<Vec<Summary>> {
        let mut q = self.conn.prepare_cached(
            "SELECT s.id, s.started_at, s.config, s.layout, s.targets, s.completed, s.ranked,
                    m.wpm, m.raw_wpm, m.accuracy, m.consistency, m.duration_s, m.attempts,
                    m.errors, m.backspaces
             FROM sessions s JOIN session_metrics m ON m.session_id = s.id
             WHERE s.profile_id = ?1 ORDER BY s.started_at DESC, s.id DESC",
        )?;
        let mut rows = q.query([profile])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let config: TestConfig = json(r, 2)?;
            let targets: Vec<String> = json(r, 4)?;
            out.push(Summary {
                id: r.get(0)?,
                started_at: r.get(1)?,
                config,
                layout: r.get(3)?,
                targets,
                completed: r.get(5)?,
                ranked: r.get(6)?,
                wpm: r.get(7)?,
                raw_wpm: r.get(8)?,
                accuracy: r.get(9)?,
                consistency: r.get(10)?,
                duration_s: r.get(11)?,
                attempts: r.get(12)?,
                errors: r.get(13)?,
                backspaces: r.get(14)?,
            });
        }
        Ok(out)
    }

    pub fn detail(&self, id: i64) -> Result<Option<Detail>> {
        let row = self
            .conn
            .query_row(
                "SELECT m.detail, d.stats, d.series, d.histogram, d.text, d.keystrokes
                 FROM session_metrics m JOIN session_data d ON d.session_id = m.session_id
                 WHERE m.session_id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((metrics, stats, series, histogram, text, keystrokes)) = row else {
            return Ok(None);
        };
        Ok(Some(Detail {
            metrics: serde_json::from_str(&metrics)?,
            stats: serde_json::from_str(&stats)?,
            series: serde_json::from_str(&series)?,
            histogram: serde_json::from_str(&histogram)?,
            text,
            keystrokes: keystrokes.as_deref().map(serde_json::from_str).transpose()?,
        }))
    }

    /// Deletes sessions and rebuilds the aggregates they contributed to.
    pub fn delete_sessions(&mut self, profile: i64, ids: &[i64]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM sessions WHERE id = ?1 AND profile_id = ?2", (id, profile))?;
        }
        rebuild(&tx, profile)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes sessions older than `before`. Returns how many there were.
    pub fn prune(&mut self, profile: i64, before: i64) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "DELETE FROM sessions WHERE profile_id = ?1 AND started_at < ?2",
            (profile, before),
        )?;
        if n > 0 {
            rebuild(&tx, profile)?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Recomputes all aggregates from the stored sessions.
    pub fn rebuild(&mut self, profile: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        rebuild(&tx, profile)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes all sessions, aggregates, plans and achievements. Exercises stay.
    pub fn reset_statistics(&mut self, profile: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for table in DERIVED.iter().chain(&["sessions", "training_plans", "achievements"]) {
            tx.execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [profile])?;
        }
        tx.commit()?;
        Ok(())
    }

    // Aggregates

    pub fn totals(&self, profile: i64) -> Result<Totals> {
        let mut t = Totals::default();
        for kind in TokenKind::ALL {
            let mut q = self.conn.prepare_cached(&format!(
                "SELECT token, data FROM {} WHERE profile_id = ?1",
                table(kind)
            ))?;
            let mut rows = q.query([profile])?;
            let map = t.map_mut(kind);
            while let Some(r) = rows.next()? {
                map.insert(r.get(0)?, json(r, 1)?);
            }
        }
        let mut q = self
            .conn
            .prepare_cached("SELECT expected, typed, count FROM confusions WHERE profile_id = ?1")?;
        let mut rows = q.query([profile])?;
        while let Some(r) = rows.next()? {
            t.confusions.insert((r.get(0)?, r.get(1)?), r.get(2)?);
        }
        let mut q = self
            .conn
            .prepare_cached("SELECT pattern, count FROM error_patterns WHERE profile_id = ?1")?;
        let mut rows = q.query([profile])?;
        while let Some(r) = rows.next()? {
            t.patterns.insert(r.get(0)?, r.get(1)?);
        }
        Ok(t)
    }

    pub fn records(&self, profile: i64) -> Result<Vec<Record>> {
        let mut q = self.conn.prepare_cached(
            "SELECT config_key, session_id, wpm, accuracy, achieved_at FROM personal_records
             WHERE profile_id = ?1 ORDER BY wpm DESC",
        )?;
        let rows = q.query_map([profile], |r| {
            Ok(Record {
                config_key: r.get(0)?,
                session_id: r.get(1)?,
                wpm: r.get(2)?,
                accuracy: r.get(3)?,
                achieved_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Oldest day first.
    pub fn activity(&self, profile: i64) -> Result<Vec<Activity>> {
        let mut q = self.conn.prepare_cached(
            "SELECT day, seconds, sessions FROM daily_activity WHERE profile_id = ?1 ORDER BY day",
        )?;
        let rows = q.query_map([profile], |r| {
            Ok(Activity { day: r.get(0)?, seconds: r.get(1)?, sessions: r.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How one token developed over the latest `limit` sessions, oldest first.
    pub fn trend(
        &self,
        profile: i64,
        kind: TokenKind,
        token: &str,
        limit: u32,
    ) -> Result<Vec<TrendPoint>> {
        let mut q = self.conn.prepare_cached(
            "SELECT s.started_at, d.stats FROM sessions s JOIN session_data d ON d.session_id = s.id
             WHERE s.profile_id = ?1 ORDER BY s.started_at DESC, s.id DESC LIMIT ?2",
        )?;
        let mut rows = q.query((profile, limit))?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let stats: SessionStats = json(r, 1)?;
            if let Some(d) = stats.map(kind).get(token).filter(|d| d.attempts > 0) {
                out.push(TrendPoint {
                    at: r.get(0)?,
                    accuracy: d.accuracy(),
                    interval_ms: d.mean_interval(),
                    attempts: d.attempts,
                });
            }
        }
        out.reverse();
        Ok(out)
    }

    // Exercises, plans and achievements

    pub fn exercises(&self, profile: i64) -> Result<Vec<Exercise>> {
        let mut q = self.conn.prepare_cached(
            "SELECT id, collection, name, text FROM custom_exercises WHERE profile_id = ?1
             ORDER BY collection, name, id",
        )?;
        let rows = q.query_map([profile], |r| {
            Ok(Exercise {
                id: r.get(0)?,
                collection: r.get(1)?,
                name: r.get(2)?,
                text: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Inserts an exercise with id 0, or updates an existing one. Returns its id.
    pub fn save_exercise(&self, profile: i64, e: &Exercise) -> Result<i64> {
        if e.text.trim().is_empty() {
            return Err(DbError::Invalid("The exercise has no text.".into()));
        }
        let or = |s: &str, default: &str| {
            if s.trim().is_empty() { default.to_owned() } else { s.trim().to_owned() }
        };
        let (collection, name) = (or(&e.collection, "My texts"), or(&e.name, "Untitled"));
        if e.id == 0 {
            self.conn.execute(
                "INSERT INTO custom_exercises (profile_id, collection, name, text, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (profile, collection, name, &e.text, unix_now()),
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.conn.execute(
            "UPDATE custom_exercises SET collection = ?1, name = ?2, text = ?3
             WHERE id = ?4 AND profile_id = ?5",
            (collection, name, &e.text, e.id, profile),
        )?;
        Ok(e.id)
    }

    pub fn rename_collection(&self, profile: i64, from: &str, to: &str) -> Result<()> {
        if to.trim().is_empty() {
            return Err(DbError::Invalid("A collection needs a name.".into()));
        }
        self.conn.execute(
            "UPDATE custom_exercises SET collection = ?1 WHERE collection = ?2 AND profile_id = ?3",
            (to.trim(), from, profile),
        )?;
        Ok(())
    }

    pub fn delete_exercise(&self, profile: i64, id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM custom_exercises WHERE id = ?1 AND profile_id = ?2",
            (id, profile),
        )?;
        Ok(())
    }

    pub fn plan(&self, profile: i64, day: &str) -> Result<Option<Plan>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT data FROM training_plans WHERE profile_id = ?1 AND day = ?2",
                (profile, day),
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.as_deref().map(serde_json::from_str).transpose()?)
    }

    pub fn save_plan(&self, profile: i64, plan: &Plan) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO training_plans (profile_id, day, data) VALUES (?1, ?2, ?3)",
            (profile, &plan.day, serde_json::to_string(plan)?),
        )?;
        Ok(())
    }

    pub fn achievements(&self, profile: i64) -> Result<Vec<(String, i64)>> {
        let mut q = self.conn.prepare_cached(
            "SELECT id, unlocked_at FROM achievements WHERE profile_id = ?1 ORDER BY unlocked_at",
        )?;
        let rows = q.query_map([profile], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn unlock(&self, profile: i64, id: &str, at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO achievements (profile_id, id, unlocked_at) VALUES (?1, ?2, ?3)",
            (profile, id, at),
        )?;
        Ok(())
    }

    pub(super) fn transaction(&mut self) -> Result<Transaction<'_>> {
        Ok(self.conn.transaction()?)
    }
}

pub(super) fn insert_session(
    tx: &Transaction<'_>,
    profile: i64,
    s: &Summary,
    d: &Detail,
) -> Result<i64> {
    tx.prepare_cached(
        "INSERT INTO sessions (profile_id, started_at, config, config_key, layout, targets, completed, ranked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        profile,
        s.started_at,
        serde_json::to_string(&s.config)?,
        s.config.key(),
        s.layout,
        serde_json::to_string(&s.targets)?,
        s.completed,
        s.ranked,
    ])?;
    let id = tx.last_insert_rowid();
    tx.prepare_cached(
        "INSERT INTO session_metrics (session_id, wpm, raw_wpm, accuracy, consistency, duration_s,
             attempts, errors, backspaces, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?
    .execute(params![
        id,
        s.wpm,
        s.raw_wpm,
        s.accuracy,
        s.consistency,
        s.duration_s,
        s.attempts,
        s.errors,
        s.backspaces,
        serde_json::to_string(&d.metrics)?,
    ])?;
    tx.prepare_cached(
        "INSERT INTO session_data (session_id, stats, series, histogram, text, keystrokes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?
    .execute(params![
        id,
        serde_json::to_string(&d.stats)?,
        serde_json::to_string(&d.series)?,
        serde_json::to_string(&d.histogram)?,
        d.text,
        d.keystrokes.as_ref().map(serde_json::to_string).transpose()?,
    ])?;
    Ok(id)
}

/// Adds one new session to the aggregates by reading and writing only the tokens it contains.
fn fold_session(
    tx: &Transaction<'_>,
    profile: i64,
    id: i64,
    s: &Summary,
    stats: &SessionStats,
) -> Result<()> {
    for kind in TokenKind::ALL {
        let mut read = tx.prepare_cached(&format!(
            "SELECT data FROM {} WHERE profile_id = ?1 AND token = ?2",
            table(kind)
        ))?;
        for (token, delta) in stats.map(kind) {
            let json: Option<String> =
                read.query_row((profile, token), |r| r.get(0)).optional()?;
            let mut a: Aggregate = match json {
                Some(json) => serde_json::from_str(&json)?,
                None => Aggregate::default(),
            };
            a.apply(delta, s.started_at);
            write_aggregate(tx, profile, kind, token, &a)?;
        }
    }
    add_counts(tx, profile, stats)?;
    add_activity(tx, profile, s.started_at, s.duration_s, 1)?;
    if s.ranked {
        offer_record(tx, profile, id, s)?;
    }
    Ok(())
}

fn write_aggregate(
    tx: &Transaction<'_>,
    profile: i64,
    kind: TokenKind,
    token: &str,
    a: &Aggregate,
) -> Result<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO {} (profile_id, token, data) VALUES (?1, ?2, ?3)",
        table(kind)
    ))?
    .execute((profile, token, serde_json::to_string(a)?))?;
    Ok(())
}

fn add_counts(tx: &Transaction<'_>, profile: i64, stats: &SessionStats) -> Result<()> {
    let mut q = tx.prepare_cached(
        "INSERT INTO confusions (profile_id, expected, typed, count) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT DO UPDATE SET count = count + excluded.count",
    )?;
    for (expected, typed, n) in &stats.confusions {
        q.execute((profile, expected, typed, n))?;
    }
    let mut q = tx.prepare_cached(
        "INSERT INTO error_patterns (profile_id, pattern, count) VALUES (?1, ?2, ?3)
         ON CONFLICT DO UPDATE SET count = count + excluded.count",
    )?;
    for (pattern, n) in &stats.patterns {
        q.execute((profile, pattern, n))?;
    }
    Ok(())
}

fn add_activity(tx: &Transaction<'_>, profile: i64, at: i64, seconds: f64, n: u32) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO daily_activity (profile_id, day, seconds, sessions) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT DO UPDATE SET seconds = seconds + excluded.seconds,
                                   sessions = sessions + excluded.sessions",
    )?
    .execute((profile, local_day(at), seconds, n))?;
    Ok(())
}

fn offer_record(tx: &Transaction<'_>, profile: i64, id: i64, s: &Summary) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO personal_records (profile_id, config_key, session_id, wpm, accuracy, achieved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT DO UPDATE SET session_id = excluded.session_id, wpm = excluded.wpm,
             accuracy = excluded.accuracy, achieved_at = excluded.achieved_at
         WHERE excluded.wpm > personal_records.wpm",
    )?
    .execute((profile, s.config.key(), id, s.wpm, s.accuracy, s.started_at))?;
    Ok(())
}

/// Replays all sessions in chronological order.
pub(super) fn rebuild(tx: &Transaction<'_>, profile: i64) -> Result<()> {
    for table in DERIVED {
        tx.execute(&format!("DELETE FROM {table} WHERE profile_id = ?1"), [profile])?;
    }
    let mut totals = Totals::default();
    let mut q = tx.prepare(
        "SELECT s.id, s.started_at, s.config_key, s.ranked, m.wpm, m.accuracy, m.duration_s, d.stats
         FROM sessions s JOIN session_metrics m ON m.session_id = s.id
                         JOIN session_data d ON d.session_id = s.id
         WHERE s.profile_id = ?1 ORDER BY s.started_at, s.id",
    )?;
    let mut rows = q.query([profile])?;
    let mut days: std::collections::BTreeMap<String, (f64, u32)> = std::collections::BTreeMap::new();
    let mut records: std::collections::BTreeMap<String, Record> = std::collections::BTreeMap::new();
    while let Some(r) = rows.next()? {
        let at: i64 = r.get(1)?;
        let stats: SessionStats = json(r, 7)?;
        totals.apply(&stats, at);
        let day = days.entry(local_day(at)).or_default();
        day.0 += r.get::<_, f64>(6)?;
        day.1 += 1;
        if r.get::<_, bool>(3)? {
            let new = Record {
                config_key: r.get(2)?,
                session_id: r.get(0)?,
                wpm: r.get(4)?,
                accuracy: r.get(5)?,
                achieved_at: at,
            };
            match records.entry(new.config_key.clone()) {
                std::collections::btree_map::Entry::Occupied(mut e) if new.wpm > e.get().wpm => {
                    e.insert(new);
                }
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(new);
                }
                std::collections::btree_map::Entry::Occupied(_) => {}
            }
        }
    }
    for kind in TokenKind::ALL {
        for (token, a) in totals.map(kind) {
            write_aggregate(tx, profile, kind, token, a)?;
        }
    }
    add_counts(
        tx,
        profile,
        &SessionStats {
            confusions: totals.confusions.into_iter().map(|((e, t), n)| (e, t, n)).collect(),
            patterns: totals.patterns,
            ..Default::default()
        },
    )?;
    for (day, (seconds, n)) in days {
        tx.execute(
            "INSERT INTO daily_activity (profile_id, day, seconds, sessions) VALUES (?1, ?2, ?3, ?4)",
            (profile, day, seconds, n),
        )?;
    }
    for r in records.into_values() {
        tx.execute(
            "INSERT INTO personal_records (profile_id, config_key, session_id, wpm, accuracy, achieved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (profile, r.config_key, r.session_id, r.wpm, r.accuracy, r.achieved_at),
        )?;
    }
    Ok(())
}
