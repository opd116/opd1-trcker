//! A database written by the previous build's bundled SQLite still opens,
//! migrates and reads with this build's (the rusqlite 0.40 → 0.41 security
//! update: libsqlite3-sys 0.38.2, SQLite 3.5x < 3.54, → 0.39.1, SQLite
//! 3.54.1). The installer never touches the DB, so a user's History and
//! Saved players must survive the SQLite upgrade as they are.
//!
//! The two fixtures under `tests/fixtures/` were written by
//! [`write_old_db_fixtures`] on the PREVIOUS lockfile (rusqlite 0.40.2), so
//! their bytes are the old SQLite's own: the header records the SQLite
//! version that last wrote the file, and the tests check it is older than
//! 3.54. Synthetic data only (public repo, R214).
//! - `db_v1_old_sqlite.db`: migration 1 only (`user_version` 1), the oldest
//!   shape a user can still have; opening it runs migrations 2, 3 and 4.
//! - `db_v4_old_sqlite.db`: the current schema (`user_version` 4) in WAL
//!   mode, as the last installer leaves it; opening it runs no migration.

use std::path::{Path, PathBuf};

use opd1_core::db::open_db;
use opd1_core::db::repo::{HistoryEntry, Match, MatchPlayer, MatchTeam, Player, Repo};
use opd1_core::wire::HistoryQueue;

const ME: &str = "00000000-0000-4000-8000-000000000001";
const MATE: &str = "00000000-0000-4000-8000-000000000002";
const FOE: &str = "00000000-0000-4000-8000-000000000003";
const MATCH: &str = "00000000-0000-4000-8000-0000000000aa";
const START_MS: i64 = 1_760_000_000_000;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The SQLite version number (e.g. 3054001) stored at offset 96 of the
/// header: the library that last wrote the file.
fn header_sqlite_version(path: &Path) -> u32 {
    let bytes = std::fs::read(path).expect("read fixture");
    u32::from_be_bytes(bytes[96..100].try_into().unwrap())
}

/// A temp copy, so the committed fixture is never rewritten by a test.
fn temp_copy(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(name), dir.path().join("opd1.db")).unwrap();
    dir
}

fn player(puuid: &str, team: &str, name: &str, tag: &str, kills: i64) -> MatchPlayer {
    MatchPlayer {
        puuid: puuid.into(),
        team_id: team.into(),
        party_id: None,
        agent_id: Some("jett".into()),
        kills,
        deaths: 15,
        assists: 5,
        score: 4000,
        rounds: Some(24),
        hs: 10,
        bs: 20,
        ls: 5,
        game_name: Some(name.into()),
        tag_line: Some(tag.into()),
        competitive_tier: Some(15),
        damage: Some(3_100),
    }
}

fn user_version(repo: &Repo) -> i64 {
    repo.conn()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn fixtures_were_written_by_the_previous_sqlite() {
    for name in ["db_v1_old_sqlite.db", "db_v4_old_sqlite.db"] {
        let v = header_sqlite_version(&fixture(name));
        assert!(
            (3_040_000..3_054_000).contains(&v),
            "{name} was last written by SQLite {v}, not by the previous build's (< 3.54)"
        );
    }
    let ours: i64 = rusqlite::Connection::open_in_memory()
        .unwrap()
        .query_row("SELECT sqlite_version()", [], |r| r.get::<_, String>(0))
        .map(|s| {
            let p: Vec<i64> = s.split('.').map(|x| x.parse().unwrap()).collect();
            p[0] * 1_000_000 + p[1] * 1_000 + p[2]
        })
        .unwrap();
    assert!(ours >= 3_054_000, "this build bundles SQLite {ours}");
}

#[test]
fn a_v1_db_from_the_previous_sqlite_migrates_and_keeps_its_rows() {
    let dir = temp_copy("db_v1_old_sqlite.db");
    let path = dir.path().join("opd1.db");
    let repo = Repo::new(open_db(&path).expect("old v1 file opens and migrates"));
    assert_eq!(user_version(&repo), 4);

    let integrity: String = repo
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");

    let stored = repo.match_rows(MATCH).unwrap().expect("old match kept");
    assert_eq!(stored.players.len(), 2);
    assert_eq!(
        stored.info.game_length_ms, None,
        "new column NULL on old rows"
    );
    let page = repo
        .match_history(ME, HistoryQueue::All, 0, 20, &|_| None)
        .unwrap();
    assert_eq!(page.all_total, 1);
    assert_eq!(page.rows[0].match_id, MATCH);
    assert_eq!(
        repo.known_name(ME, MATE).unwrap().map(|k| k.name),
        Some("Mate".to_string())
    );

    // The migrated file takes new writes (migration 4's tables) and reopens.
    repo.set_saved(MATE, true, START_MS + 1).unwrap();
    drop(repo);
    let repo = Repo::new(open_db(&path).expect("reopen is a no-op"));
    assert_eq!(user_version(&repo), 4);
    assert!(repo.is_saved(MATE).unwrap());
}

#[test]
fn a_v4_db_from_the_previous_sqlite_opens_with_history_and_saved_players() {
    let dir = temp_copy("db_v4_old_sqlite.db");
    let path = dir.path().join("opd1.db");
    let repo = Repo::new(open_db(&path).expect("old v4 file opens"));
    assert_eq!(user_version(&repo), 4);

    let integrity: String = repo
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let mode: String = repo
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode.to_lowercase(), "wal");

    let page = repo
        .match_history(ME, HistoryQueue::Competitive, 0, 20, &|_| None)
        .unwrap();
    assert_eq!(page.competitive_total, 1);
    let row = &page.rows[0];
    assert_eq!(row.match_id, MATCH);
    assert_eq!(row.kills, Some(22));
    assert_eq!(row.rounds_won, Some(13));

    let saved = repo.saved_rows(Some(ME)).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].puuid, MATE);
    assert_eq!(saved[0].note, "Smokes well");
    assert_eq!(saved[0].with.games, 1);
    assert_eq!(
        saved[0].known_name.as_ref().map(|k| k.name.as_str()),
        Some("Mate")
    );
    assert_eq!(repo.get_state("probe").unwrap().as_deref(), Some("kept"));

    // New writes land and survive a reopen.
    repo.set_note(MATE, "Smokes very well", START_MS + 2)
        .unwrap();
    drop(repo);
    let repo = Repo::new(open_db(&path).unwrap());
    assert_eq!(
        repo.note(MATE).unwrap().as_deref(),
        Some("Smokes very well")
    );
}

/// Writes the two fixtures. Run it ONLY on the previous build's lockfile
/// (the point is the old SQLite's bytes):
/// `OPD1_WRITE_OLD_DB_FIXTURES=1 cargo test -p opd1-core --test db_upgrade -- --ignored`
#[test]
#[ignore = "writes the committed fixtures; run on the previous lockfile only"]
fn write_old_db_fixtures() {
    if std::env::var_os("OPD1_WRITE_OLD_DB_FIXTURES").is_none() {
        return;
    }
    let teams = [
        MatchTeam {
            team_id: "Blue".into(),
            won: true,
            rounds_won: Some(13),
            rounds_won_h1: Some(7),
        },
        MatchTeam {
            team_id: "Red".into(),
            won: false,
            rounds_won: Some(9),
            rounds_won_h1: Some(5),
        },
    ];
    let m = Match {
        match_id: MATCH.into(),
        map_id: "/Game/Maps/Ascent/Ascent".into(),
        queue_id: "competitive".into(),
        start_ms: START_MS,
        winning_team: Some("Blue".into()),
        is_ranked: true,
        rounds_played: Some(22),
        game_length_ms: Some(2_280_000),
    };

    // v1: migration 1 only, written with the raw old connection.
    let v1 = fixture("db_v1_old_sqlite.db");
    let _ = std::fs::remove_file(&v1);
    {
        let conn = rusqlite::Connection::open(&v1).unwrap();
        conn.execute_batch(include_str!("fixtures/schema_v1.sql"))
            .unwrap();
        conn.execute_batch(&format!(
            "PRAGMA user_version = 1;
             INSERT INTO matches VALUES ('{MATCH}', '/Game/Maps/Ascent/Ascent', 'competitive', {START_MS}, 'Blue', 1, 22);
             INSERT INTO match_teams VALUES ('{MATCH}', 'Blue', 1, 13), ('{MATCH}', 'Red', 0, 9);
             INSERT INTO match_players VALUES
                ('{MATCH}', '{ME}', 'Blue', NULL, 'jett', 22, 15, 5, 4000, 22, 10, 20, 5, 'Self', '111'),
                ('{MATCH}', '{MATE}', 'Blue', NULL, 'omen', 14, 16, 9, 3000, 22, 6, 20, 5, 'Mate', '222');
             INSERT INTO history_index VALUES ('{ME}', '{MATCH}', 'competitive', {START_MS});
             VACUUM;"
        ))
        .unwrap();
    }

    // v4: the current schema through the old build's own `open_db` (WAL).
    let v4 = fixture("db_v4_old_sqlite.db");
    let _ = std::fs::remove_file(&v4);
    {
        let repo = Repo::new(open_db(&v4).unwrap());
        for (puuid, name, tag) in [
            (ME, "Self", "111"),
            (MATE, "Mate", "222"),
            (FOE, "Foe", "333"),
        ] {
            repo.upsert_player(&Player {
                puuid: puuid.into(),
                game_name: name.into(),
                tag_line: tag.into(),
                account_level: 120,
                card_id: String::new(),
                updated_ms: START_MS,
            })
            .unwrap();
        }
        repo.upsert_match(
            &m,
            &teams,
            &[
                player(ME, "Blue", "Self", "111", 22),
                player(MATE, "Blue", "Mate", "222", 14),
                player(FOE, "Red", "Foe", "333", 18),
            ],
        )
        .unwrap();
        repo.index_history(
            ME,
            &[HistoryEntry {
                match_id: MATCH.into(),
                queue_id: "competitive".into(),
                start_ms: START_MS,
            }],
        )
        .unwrap();
        repo.set_saved(MATE, true, START_MS).unwrap();
        repo.set_note(MATE, "Smokes well", START_MS).unwrap();
        repo.set_state("probe", "kept").unwrap();
        repo.conn()
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    for ext in ["db-wal", "db-shm"] {
        let _ = std::fs::remove_file(v4.with_extension(ext));
    }
}
