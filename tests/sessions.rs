//! Complete sessions through storage, statistics, profiles, backup and recovery.

mod common;

use common::{Typist, fill, simulate};
use keywright::analytics::stats::TokenKind;
use keywright::analytics::weakness::WeaknessParams;
use keywright::config::settings::Settings;
use keywright::db::repository::{Exercise, Repository};
use keywright::db::worker::open_or_recover;
use keywright::db::{backup, unix_now};
use keywright::session::TestConfig;
use keywright::snapshot::Snapshot;

fn params() -> WeaknessParams {
    WeaknessParams::default()
}

#[test]
fn a_history_survives_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("k.db");
    let now = unix_now();
    let before = {
        let mut repo = Repository::open(&path).unwrap();
        fill(&mut repo, 1, 12, 3, now);
        Snapshot::load(&repo, 1, &params()).unwrap().0
    };
    let repo = Repository::open(&path).unwrap();
    let after = Snapshot::load(&repo, 1, &params()).unwrap().0;
    assert_eq!(after.sessions.len(), 12);
    assert_eq!(before.sessions, after.sessions);
    assert_eq!(before.totals, after.totals);
    assert_eq!(before.records, after.records);
    for s in &after.sessions {
        let d = repo.detail(s.id).unwrap().unwrap();
        assert_eq!(d.metrics.wpm, s.wpm);
        assert!(!d.series.is_empty());
    }
}

#[test]
fn weak_keys_of_a_typist_are_found() {
    let mut repo = Repository::in_memory().unwrap();
    fill(&mut repo, 1, 24, 4, unix_now());
    let data = Snapshot::load(&repo, 1, &params()).unwrap().0;
    let weak: Vec<&str> = data.ranking.weak_chars().map(|a| a.token.as_str()).collect();
    assert_eq!(weak.first(), Some(&"p"), "{weak:?}");
    assert!(!weak.contains(&"e") && !weak.contains(&"t"), "{weak:?}");
}

#[test]
fn profiles_do_not_mix() {
    let mut repo = Repository::in_memory().unwrap();
    let other = repo.create_profile("Other").unwrap();
    fill(&mut repo, 1, 6, 3, unix_now());
    let empty = Snapshot::load(&repo, other, &params()).unwrap().0;
    assert!(empty.sessions.is_empty() && empty.totals.chars.is_empty() && empty.records.is_empty());

    fill(&mut repo, other, 3, 3, unix_now());
    let first = Snapshot::load(&repo, 1, &params()).unwrap().0;
    repo.delete_profile(other).unwrap();
    let again = Snapshot::load(&repo, 1, &params()).unwrap().0;
    assert_eq!(first.sessions, again.sessions);
    assert_eq!(first.totals, again.totals);
}

#[test]
fn deleting_sessions_equals_never_having_typed_them() {
    let now = unix_now();
    let mut a = Repository::in_memory().unwrap();
    let mut b = Repository::in_memory().unwrap();
    fill(&mut a, 1, 5, 5, now);
    fill(&mut b, 1, 5, 5, now);
    let (s, d) =
        simulate(&TestConfig::default(), 99, now, &Typist { wpm: 150.0, ..Default::default() });
    let id = b.save_session(1, &s, &d).unwrap();
    assert_ne!(a.records(1).unwrap(), b.records(1).unwrap());
    b.delete_sessions(1, &[id]).unwrap();
    assert_eq!(a.totals(1).unwrap(), b.totals(1).unwrap());
    assert_eq!(a.records(1).unwrap(), b.records(1).unwrap());
}

#[test]
fn backup_restores_everything_as_a_new_profile() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("backup.json");
    let mut repo = Repository::in_memory().unwrap();
    fill(&mut repo, 1, 8, 2, unix_now());
    let e = Exercise { id: 0, collection: "C".into(), name: "N".into(), text: "some text".into() };
    repo.save_exercise(1, &e).unwrap();
    let mut settings = Settings::default();
    settings.training.target_wpm = 123;
    backup::export(&repo, 1, settings.clone(), &file).unwrap();

    let (id, restored) = backup::import(&mut repo, backup::read(&file).unwrap()).unwrap();
    assert_ne!(id, 1);
    assert_eq!(restored, settings);
    assert_eq!(repo.totals(1).unwrap(), repo.totals(id).unwrap());
    assert_eq!(repo.sessions(id).unwrap().len(), 8);
    assert_eq!(repo.exercises(id).unwrap()[0].text, "some text");
}

#[test]
fn a_damaged_backup_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("backup.json");
    let mut repo = Repository::in_memory().unwrap();
    fill(&mut repo, 1, 2, 2, unix_now());
    backup::export(&repo, 1, Settings::default(), &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    for broken in [&text[..text.len() / 2], "", "{}", "[1,2]"] {
        std::fs::write(&file, broken).unwrap();
        assert!(backup::read(&file).is_err());
    }
    assert_eq!(repo.profiles().unwrap().len(), 1);
}

#[test]
fn csv_files_have_a_row_per_item() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.csv"), dir.path().join("b.csv"));
    let mut repo = Repository::in_memory().unwrap();
    fill(&mut repo, 1, 4, 2, unix_now());
    backup::sessions_csv(&repo.sessions(1).unwrap(), &a).unwrap();
    let totals = repo.totals(1).unwrap();
    backup::statistics_csv(&totals, &b).unwrap();
    assert_eq!(std::fs::read_to_string(a).unwrap().lines().count(), 5);
    let rows: usize = TokenKind::ALL.iter().map(|k| totals.map(*k).len()).sum();
    assert!(std::fs::read_to_string(b).unwrap().lines().count() > rows);
}

#[test]
fn a_file_that_is_no_database_is_kept_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("k.db");
    std::fs::write(&path, b"this is not a database, but it may matter to someone".repeat(50))
        .unwrap();
    let (repo, warning) = open_or_recover(&path);
    assert!(warning.is_some());
    let mut repo = repo.unwrap();
    fill(&mut repo, 1, 1, 1, unix_now());
    drop(repo);
    let kept = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .any(|f| std::fs::read(f.path()).is_ok_and(|b| b.starts_with(b"this is not a database")));
    assert!(kept);
}

#[test]
fn a_write_that_was_cut_off_leaves_the_last_complete_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("k.db");
    let mut repo = Repository::open(&path).unwrap();
    fill(&mut repo, 1, 3, 3, unix_now());
    // Copying the files while the connection is open is what a power loss leaves behind.
    let crash = dir.path().join("crash");
    std::fs::create_dir(&crash).unwrap();
    for f in ["k.db", "k.db-wal"] {
        if dir.path().join(f).exists() {
            std::fs::copy(dir.path().join(f), crash.join(f)).unwrap();
        }
    }
    let wal = crash.join("k.db-wal");
    if let Ok(bytes) = std::fs::read(&wal) {
        std::fs::write(&wal, &bytes[..bytes.len().saturating_sub(100)]).unwrap();
    }
    let (after, warning) = open_or_recover(&crash.join("k.db"));
    assert!(warning.is_none(), "{warning:?}");
    let after = after.unwrap();
    let sessions = after.sessions(1).unwrap();
    assert!((2..=3).contains(&sessions.len()), "{}", sessions.len());
    for s in sessions {
        assert!(after.detail(s.id).unwrap().is_some());
    }
}
