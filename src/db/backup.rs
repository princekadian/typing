//! JSON backups and CSV export.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::repository::{Detail, Exercise, Repository, insert_session, rebuild};
use super::{DbError, Result, unix_now};
use crate::analytics::stats::{TokenKind, Totals};
use crate::config::settings::Settings;
use crate::session::{Content, Summary};

const FORMAT: &str = "keywright-backup";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 2 << 30;

#[derive(Serialize, Deserialize)]
pub struct Backup {
    format: String,
    version: u32,
    profile: String,
    created_at: i64,
    settings: Settings,
    exercises: Vec<Exercise>,
    achievements: Vec<(String, i64)>,
    sessions: Vec<(Summary, Detail)>,
}

pub fn export(repo: &Repository, profile: i64, settings: Settings, path: &Path) -> Result<()> {
    let name = repo
        .profiles()?
        .into_iter()
        .find(|p| p.id == profile)
        .ok_or_else(|| DbError::Invalid("The profile does not exist.".into()))?
        .name;
    let mut sessions = Vec::new();
    for s in repo.sessions(profile)? {
        let detail = repo.detail(s.id)?.unwrap_or_default();
        sessions.push((s, detail));
    }
    let backup = Backup {
        format: FORMAT.into(),
        version: VERSION,
        profile: name,
        created_at: unix_now(),
        settings,
        exercises: repo.exercises(profile)?,
        achievements: repo.achievements(profile)?,
        sessions,
    };
    write_file(path, |w| Ok(serde_json::to_writer(w, &backup)?))
}

/// Writes beside the destination first, so a failed export never replaces a good file.
fn write_file(path: &Path, f: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".part");
    let mut w = BufWriter::new(std::fs::File::create(&temp)?);
    f(&mut w)?;
    w.flush()?;
    drop(w);
    std::fs::rename(&temp, path)?;
    Ok(())
}

/// Reads and validates a backup without touching the database.
pub fn read(path: &Path) -> Result<Backup> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_BYTES {
        return Err(DbError::Invalid("The file is too large to be a backup.".into()));
    }
    let mut b: Backup = serde_json::from_reader(BufReader::new(file))
        .map_err(|e| DbError::Invalid(format!("This is not a valid backup: {e}")))?;
    if b.format != FORMAT {
        return Err(DbError::Invalid("This is not a Keywright backup.".into()));
    }
    if b.version > VERSION {
        return Err(DbError::Invalid("This backup was made by a newer version.".into()));
    }
    for (i, (s, d)) in b.sessions.iter().enumerate() {
        check(s, d)
            .map_err(|why| DbError::Invalid(format!("Session {} is invalid: {why}", i + 1)))?;
    }
    b.settings.sanitize();
    Ok(b)
}

fn check(s: &Summary, d: &Detail) -> std::result::Result<(), &'static str> {
    let speed = |v: f64| v.is_finite() && (0.0..=2000.0).contains(&v);
    let percent = |v: f64| v.is_finite() && (0.0..=100.0).contains(&v);
    if !speed(s.wpm) || !speed(s.raw_wpm) {
        return Err("speed out of range");
    }
    if !percent(s.accuracy) || !s.consistency.is_none_or(percent) {
        return Err("percentage out of range");
    }
    if !s.duration_s.is_finite() || !(0.0..=86_400.0).contains(&s.duration_s) {
        return Err("duration out of range");
    }
    if s.started_at < 0 || s.started_at > unix_now() + 86_400 {
        return Err("date out of range");
    }
    if s.errors > s.attempts {
        return Err("more errors than attempts");
    }
    for kind in TokenKind::ALL {
        for (token, delta) in d.stats.map(kind) {
            if token.is_empty() || delta.correct > delta.attempts {
                return Err("inconsistent key statistics");
            }
        }
    }
    Ok(())
}

/// Imports a backup as a new profile in one transaction, so existing data cannot be damaged.
pub fn import(repo: &mut Repository, backup: Backup) -> Result<(i64, Settings)> {
    let taken: Vec<String> = repo.profiles()?.into_iter().map(|p| p.name).collect();
    let base: String = match backup.profile.trim() {
        "" => "Imported".into(),
        name => name.chars().take(50).collect(),
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base} {n}");
        n += 1;
    }

    let tx = repo.transaction()?;
    tx.execute("INSERT INTO profiles (name, created_at) VALUES (?1, ?2)", (&name, unix_now()))?;
    let profile = tx.last_insert_rowid();
    let mut ids = HashMap::new();
    for e in &backup.exercises {
        tx.execute(
            "INSERT INTO custom_exercises (profile_id, collection, name, text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (profile, &e.collection, &e.name, &e.text, unix_now()),
        )?;
        ids.insert(e.id, tx.last_insert_rowid());
    }
    for (mut summary, detail) in backup.sessions {
        if let Content::Custom(id) = &mut summary.config.content {
            // Zero marks an exercise that no longer exists.
            *id = ids.get(id).copied().unwrap_or(0);
        }
        insert_session(&tx, profile, &summary, &detail)?;
    }
    for (id, at) in &backup.achievements {
        tx.execute(
            "INSERT OR IGNORE INTO achievements (profile_id, id, unlocked_at) VALUES (?1, ?2, ?3)",
            (profile, id, at),
        )?;
    }
    rebuild(&tx, profile)?;
    tx.commit()?;
    Ok((profile, backup.settings))
}

/// Quotes a field, and defuses text that a spreadsheet would run as a formula.
fn field(s: &str) -> String {
    let s =
        if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

pub fn sessions_csv(sessions: &[Summary], path: &Path) -> Result<()> {
    let mut out = String::from(
        "id,started_at_utc,mode,test,layout,language,completed,ranked,duration_s,wpm,raw_wpm,\
         accuracy_pct,consistency_pct,attempts,errors,backspaces\n",
    );
    for s in sessions {
        let time = jiff::Timestamp::from_second(s.started_at)
            .map_or_else(|_| String::new(), |t| t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string());
        let consistency = s.consistency.map_or_else(String::new, |c| format!("{c:.2}"));
        let _ = writeln!(
            out,
            "{},{time},{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{consistency},{},{},{}",
            s.id,
            s.config.mode.label(),
            field(&s.config.label()),
            field(&s.layout),
            s.config.language.label(),
            s.completed,
            s.ranked,
            s.duration_s,
            s.wpm,
            s.raw_wpm,
            s.accuracy,
            s.attempts,
            s.errors,
            s.backspaces,
        );
    }
    write_file(path, |w| Ok(w.write_all(out.as_bytes())?))
}

pub fn statistics_csv(totals: &Totals, path: &Path) -> Result<()> {
    let mut out = String::from(
        "kind,token,opportunities,attempts,correct,accuracy_pct,recent_accuracy_pct,\
         first_attempt_accuracy_pct,corrections,mean_interval_ms,median_interval_ms\n",
    );
    for (kind, name) in [
        (TokenKind::Char, "character"),
        (TokenKind::Key, "physical key"),
        (TokenKind::Bigram, "bigram"),
        (TokenKind::Trigram, "trigram"),
    ] {
        let mut rows: Vec<_> = totals.map(kind).iter().collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        for (token, a) in rows {
            let ms = |v: Option<f64>| v.map_or_else(String::new, |v| format!("{v:.1}"));
            let _ = writeln!(
                out,
                "{name},{},{},{},{},{:.2},{:.2},{:.2},{},{},{}",
                field(token),
                a.opportunities,
                a.attempts,
                a.correct,
                a.accuracy(),
                a.recent_accuracy(),
                a.first_attempt_accuracy(),
                a.corrections,
                ms(a.mean_interval()),
                ms(a.median_interval()),
            );
        }
    }
    write_file(path, |w| Ok(w.write_all(out.as_bytes())?))
}

#[cfg(test)]
mod tests {
    use super::field;

    #[test]
    fn csv_fields_are_safe() {
        assert_eq!(field("plain"), "plain");
        assert_eq!(field("a,\"b\""), "\"a,\"\"b\"\"\"");
        assert_eq!(field("=1+1"), "'=1+1");
        assert_eq!(field("-"), "'-");
    }
}
