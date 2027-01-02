//! Schema migrations: numbered pairs of SQL files embedded in the binary. The schema version is kept in
//! `PRAGMA user_version`.

use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use super::{BUSY_TIMEOUT, Error};

/// How long to wait for another process that migrates the same database: a large one on a slow disk takes its time.
const MIGRATION_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub(super) struct Migration {
    pub(super) name: &'static str,
    pub(super) up: &'static str,
    pub(super) down: &'static str,
}

macro_rules! migration {
    ($name:literal) => {
        Migration {
            name: $name,
            up: include_str!(concat!("../../migrations/", $name, ".up.sql")),
            down: include_str!(concat!("../../migrations/", $name, ".down.sql")),
        }
    };
}

/// Every migration in order; the version after applying `MIGRATIONS[i]` is `i + 1`.
pub(super) const MIGRATIONS: &[Migration] = &[
    migration!("0001_accounts"),
    migration!("0002_library"),
    migration!("0003_jobs"),
    migration!("0004_immich"),
    migration!("0005_timeline"),
    migration!("0006_uploads"),
    migration!("0007_sync"),
    migration!("0008_immich_albums"),
    migration!("0009_nightly"),
    migration!("0010_scrub"),
    migration!("0011_duplicates"),
    migration!("0012_live_updates"),
    migration!("0013_passkeys"),
    migration!("0014_rules_seq"),
    migration!("0015_album_links"),
    migration!("0016_oidc"),
    migration!("0017_trash_notices"),
    migration!("0018_notice_settings"),
    migration!("0019_immich_progress"),
    migration!("0020_places"),
    migration!("0021_search"),
    migration!("0022_clips"),
    migration!("0023_people"),
    migration!("0024_corrections"),
    migration!("0025_upload_library"),
    migration!("0026_backups"),
    migration!("0027_edits"),
    migration!("0028_drawn_faces"),
    migration!("0029_edit_history"),
    migration!("0030_imports"),
    migration!("0031_shared_albums"),
    migration!("0032_smart_albums"),
    migration!("0033_edit_styles"),
    migration!("0034_album_covers"),
    migration!("0035_photo_texts"),
    migration!("0036_guest_files"),
    migration!("0037_search_words"),
    migration!("0038_german_places"),
    migration!("0039_shown_size"),
    migration!("0040_added_order"),
    migration!("0041_navigation"),
    migration!("0042_collections"),
    migration!("0043_contents"),
    migration!("0044_pins"),
    migration!("0045_labels"),
    migration!("0046_trips"),
    migration!("0047_assets_taken"),
    migration!("0048_hidden"),
    migration!("0049_sidecars"),
    migration!("0050_trims"),
    migration!("0051_link_originals"),
    migration!("0052_versions"),
    migration!("0053_paused_jobs"),
    migration!("0054_schedules"),
    migration!("0055_folder_import"),
    migration!("0056_raw_process"),
    migration!("0057_light_origins"),
    migration!("0058_raw_sizes"),
    migration!("0059_doubted_faces"),
    migration!("0060_subject_maps"),
    migration!("0061_subject_kinds"),
    migration!("0062_persons_of_photos"),
    migration!("0063_everyone_in_photos"),
];

/// Brings the schema to `target` (at most `migrations.len()`), up or down.
pub(super) fn migrate_to(conn: &mut Connection, migrations: &[Migration], target: usize) -> Result<(), Error> {
    migrate_after(conn, migrations, target, |_| Ok(()))
}

/// Like [`migrate_to`], once `prepare` succeeded for the version found. It runs only if there is something to migrate, and
/// nobody else can write from then until the end.
///
/// All steps are one transaction. If one fails or the process is killed, the database is as it was, and the version of the
/// server that used it so far still can.
pub(super) fn migrate_after(
    conn: &mut Connection,
    migrations: &[Migration],
    target: usize,
    prepare: impl FnOnce(usize) -> Result<(), Error>,
) -> Result<(), Error> {
    // Without the lock, which a server that runs beside may hold.
    if known_version(conn, migrations)? == target {
        return Ok(());
    }
    conn.busy_timeout(MIGRATION_TIMEOUT)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another process, such as `invite-admin` next to a server that starts, may have migrated in the meantime.
    let current = known_version(&tx, migrations)?;
    if current != target {
        prepare(current)?;
        for migration in migrations.iter().take(target).skip(current) {
            step(&tx, migration.name, migration.up)?;
        }
        for migration in migrations.iter().take(current).skip(target).rev() {
            step(&tx, migration.name, migration.down)?;
        }
        tx.execute_batch(&format!("PRAGMA user_version = {target}"))?;
    }
    tx.commit()?;
    Ok(conn.busy_timeout(BUSY_TIMEOUT)?)
}

fn known_version(conn: &Connection, migrations: &[Migration]) -> Result<usize, Error> {
    let found = version(conn)?;
    if found > migrations.len() {
        return Err(Error::SchemaTooNew { found, latest: migrations.len() });
    }
    Ok(found)
}

fn step(tx: &Transaction<'_>, name: &'static str, sql: &str) -> Result<(), Error> {
    tx.execute_batch(sql).map_err(|source| Error::Migration { name, source })
}

pub(super) fn version(conn: &Connection) -> Result<usize, Error> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    usize::try_from(version).map_err(|_| Error::UnknownVersion(version))
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::thread;
    use std::time::Duration;

    use rusqlite::types::Value;
    use rusqlite::{Connection, TransactionBehavior};

    use super::{MIGRATIONS, Migration, migrate_to, version};
    use crate::store::{BUSY_TIMEOUT, Error, Store, configure, enter_wal};

    fn schema(conn: &Connection) -> Vec<(String, String, Option<String>)> {
        let mut statement = conn
            .prepare("SELECT type, name, sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name")
            .expect("prepare");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    fn database_at(target: usize) -> Connection {
        let mut conn = Connection::open_in_memory().expect("open");
        configure(&conn).expect("configure");
        migrate_to(&mut conn, MIGRATIONS, target).expect("migrate");
        conn
    }

    #[test]
    fn migrations_are_numbered_in_order() {
        for (index, migration) in MIGRATIONS.iter().enumerate() {
            let prefix = format!("{:04}_", index + 1);
            assert!(migration.name.starts_with(&prefix), "{} should start with {prefix}", migration.name);
        }
    }

    #[test]
    fn every_version_migrates_up_to_the_latest() {
        let latest = schema(&database_at(MIGRATIONS.len()));
        for start in 0..=MIGRATIONS.len() {
            let mut conn = database_at(start);
            migrate_to(&mut conn, MIGRATIONS, MIGRATIONS.len()).expect("migrate up");
            assert_eq!(version(&conn).expect("version"), MIGRATIONS.len());
            assert_eq!(schema(&conn), latest, "migrating up from version {start}");
        }
    }

    #[test]
    fn every_down_migration_restores_the_earlier_schema() {
        for target in (0..MIGRATIONS.len()).rev() {
            let mut conn = database_at(MIGRATIONS.len());
            migrate_to(&mut conn, MIGRATIONS, target).expect("migrate down");
            assert_eq!(version(&conn).expect("version"), target);
            assert_eq!(schema(&conn), schema(&database_at(target)), "migrating down to version {target}");
        }
        assert_eq!(schema(&database_at(0)), []);
    }

    /// Every row, also those that refer to the users, whose table a migration on the way makes anew.
    #[test]
    fn many_migrations_at_once_do_what_they_do_one_by_one() {
        let filled = || {
            let conn = database_at(15);
            conn.execute_batch(
                "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
                 VALUES ('u1', 'anna', 'Anna', 'hash', 1, 0, 1), ('u2', 'ben', 'Ben', 'hash', 0, 0, 2); \
                 INSERT INTO libraries (id, kind, owner_id, created_at, seq) \
                 VALUES ('l1', 'personal', 'u1', 0, 1), ('l2', 'personal', 'u2', 0, 2); \
                 INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, caption, created_at, seq) \
                 VALUES ('a', 'l1', 'u1', 'image', 0, 'A day at sea', 0, 1), ('b', 'l2', 'u2', 'video', 1, NULL, 5, 2); \
                 INSERT INTO albums (id, user_id, name, created_at, seq) VALUES ('c', 'u1', 'Summer', 0, 3); \
                 INSERT INTO album_assets (album_id, asset_id, added_at, seq) VALUES ('c', 'a', 0, 3);",
            )
            .expect("rows");
            conn
        };
        let (mut at_once, mut one_by_one) = (filled(), filled());

        migrate_to(&mut at_once, MIGRATIONS, MIGRATIONS.len()).expect("at once");
        for target in 16..=MIGRATIONS.len() {
            migrate_to(&mut one_by_one, MIGRATIONS, target).expect("one by one");
        }

        // A migration notes when it ran.
        for conn in [&at_once, &one_by_one] {
            conn.execute_batch("UPDATE settings SET snapshots_since = 0").expect("the same time");
        }
        assert_eq!(rows(&at_once, MIGRATIONS.len()), rows(&one_by_one, MIGRATIONS.len()));
        let broken = at_once.prepare("PRAGMA foreign_key_check").expect("prepare").exists([]).expect("check");
        assert!(!broken);
    }

    /// The rows of every table of the schema `at` a version, as `conn` holds them now.
    fn rows(conn: &Connection, at: usize) -> Vec<(String, Vec<Vec<Value>>)> {
        let tables = schema(&database_at(at)).into_iter().filter(|(kind, ..)| kind == "table");
        tables
            .map(|(_, table, _)| {
                let mut statement = conn.prepare(&format!("SELECT * FROM {table}")).expect("prepare");
                let columns = statement.column_count();
                let rows = statement
                    .query_map([], |row| (0..columns).map(|column| row.get(column)).collect::<Result<Vec<Value>, _>>())
                    .expect("query");
                let rows = rows.collect::<Result<_, _>>().expect("rows");
                (table, rows)
            })
            .collect()
    }

    #[test]
    fn what_the_grouping_said_before_is_doubted_and_what_users_said_is_not() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_doubted_faces")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO people (id, library_id, created_at, seq) VALUES ('p', 'l', 0, 3); \
             INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
                 person_id, by_hand, suggested_person_id, created_at, seq) \
               VALUES ('given', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', 'p', 0, NULL, 0, 3), \
                 ('said', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', 'p', 1, NULL, 0, 3), \
                 ('nobody', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', NULL, 0, 'p', 0, 3);",
        )
        .expect("faces");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let doubted = "SELECT group_concat(id) FROM faces WHERE doubted = 1";
        assert_eq!(conn.query_row(doubted, [], |row| row.get::<_, String>(0)).expect("faces"), "given");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
        assert_eq!(schema(&conn), schema(&database_at(after - 1)));
    }

    #[test]
    fn maps_of_subjects_have_a_hash_and_a_finding_names_one_of_its_photo() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_subject_maps")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 3);",
        )
        .expect("photos");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(conn.query_row("SELECT subjects_enabled FROM settings", [], |row| row.get(0)), Ok(0));
        let map = "a".repeat(64);
        let finding =
            "INSERT INTO subject_findings (asset_id, model, source_sha256, map_sha256) VALUES (?1, 'm', 's', ?2)";
        conn.execute("INSERT INTO subject_maps (asset_id, sha256, content) VALUES ('a', ?1, x'01')", [&map])
            .expect("a map");
        assert!(conn.execute(finding, ("b", &map)).is_err(), "it is of another photo");
        conn.execute(finding, ("a", &map)).expect("found");
        conn.execute(finding, ("b", None::<&str>)).expect("no subject");
        for sha256 in ["a".repeat(63), "A".repeat(64)] {
            let kept =
                conn.execute("INSERT INTO subject_maps (asset_id, sha256, content) VALUES ('b', ?1, x'')", [sha256]);
            assert!(kept.is_err());
        }
        conn.execute("DELETE FROM subject_maps", []).expect_err("the finding names it");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
    }

    #[test]
    fn a_photo_has_a_finding_for_each_kind_of_subject_and_keeps_all_its_maps() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_subject_kinds")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 3); \
             INSERT INTO subject_maps (asset_id, sha256, content) \
               VALUES ('a', printf('%064d', 1), x'01'), ('a', printf('%064d', 2), x'02'); \
             INSERT INTO subject_findings (asset_id, model, source_sha256, map_sha256) \
               VALUES ('a', 'm', 's', printf('%064d', 2)), ('b', 'm', 's', NULL);",
        )
        .expect("photos with maps");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let kinds = "SELECT (SELECT group_concat(kind || hex(content), ' ' ORDER BY content) FROM subject_maps) \
            || ', ' || (SELECT group_concat(asset_id || kind, ' ' ORDER BY asset_id) FROM subject_findings)";
        let kinds: String = conn.query_row(kinds, [], |row| row.get(0)).expect("what there is");
        assert_eq!(kinds, "subject01 subject02, asubject bsubject");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        let finding = "INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
            VALUES ('a', 'sky', 'm', 's', printf('%064d', ?1))";
        conn.execute(finding, [2]).expect_err("that map is of the subject");
        let map =
            "INSERT INTO subject_maps (asset_id, kind, sha256, content) VALUES ('a', ?1, printf('%064d', ?2), x'02')";
        for number in [2, 3] {
            conn.execute(map, ("sky", number)).expect("a map of the sky");
        }
        conn.execute(map, ("person", 4)).expect_err("nothing else is found");
        conn.execute(finding, [2]).expect("found");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let maps = "SELECT group_concat(sha256 + 0, ' ' ORDER BY sha256) FROM subject_maps";
        assert_eq!(conn.query_row(maps, [], |row| row.get::<_, String>(0)).expect("maps"), "1 2 3");
        let findings =
            "SELECT group_concat(asset_id || ifnull(map_sha256 + 0, ''), ' ' ORDER BY asset_id) FROM subject_findings";
        assert_eq!(conn.query_row(findings, [], |row| row.get::<_, String>(0)).expect("findings"), "a2 b");
    }

    #[test]
    fn a_photo_keeps_what_was_found_when_persons_come_and_their_maps_when_they_go() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_persons_of_photos")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO subject_maps (asset_id, kind, sha256, content) \
               VALUES ('a', 'subject', printf('%064d', 1), x'01'), ('a', 'sky', printf('%064d', 2), x'02'); \
             INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
               VALUES ('a', 'subject', 'm', 's', printf('%064d', 1)), ('a', 'sky', 'm', 's', NULL);",
        )
        .expect("a photo with maps");
        let before = rows(&conn, after - 1);
        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        let map = "INSERT INTO subject_maps (asset_id, kind, sha256, content) VALUES ('a', 'person', printf('%064d', ?1), x'03')";
        for number in [1, 3] {
            conn.execute(map, [number]).expect("a map of a person");
        }
        let finding = "INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
            VALUES ('a', 'person', 'm', 's', iif(?1, printf('%064d', 3), NULL))";
        let person = "INSERT INTO found_persons (asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height) \
            VALUES ('a', ?1, printf('%064d', ?2), 0, 0, 1, 1)";
        conn.execute(person, [0, 3]).expect_err("nobody looked");
        conn.execute(finding, [true]).expect_err("a photo may have several");
        conn.execute(finding, [false]).expect("looked");
        conn.execute(person, [0, 3]).expect("found");
        conn.execute(person, [1, 2]).expect_err("that is the sky");
        conn.execute("DELETE FROM subject_findings WHERE kind = 'person'", []).expect("forgotten");
        assert_eq!(conn.query_row("SELECT count(*) FROM found_persons", [], |row| row.get(0)), Ok(0));
        conn.execute(finding, [false]).expect("looked");
        conn.execute(person, [0, 3]).expect("found");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let maps = "SELECT group_concat(kind || (sha256 + 0), ' ' ORDER BY sha256) FROM subject_maps";
        assert_eq!(conn.query_row(maps, [], |row| row.get::<_, String>(0)).expect("maps"), "subject1 sky2 subject3");
        let findings = "SELECT group_concat(kind, ' ' ORDER BY kind) FROM subject_findings";
        assert_eq!(conn.query_row(findings, [], |row| row.get::<_, String>(0)).expect("findings"), "sky subject");
    }

    /// What there is of the subjects of photos and the edits of them, row by row.
    fn found_in_photos(conn: &Connection) -> [String; 4] {
        let maps =
            "SELECT group_concat(kind || (sha256 + 0) || hex(content), ' ' ORDER BY kind, sha256) FROM subject_maps";
        let findings =
            "SELECT group_concat(kind || model || ifnull(map_sha256 + 0, ''), ' ' ORDER BY kind) FROM subject_findings";
        let persons = "SELECT group_concat(place || ':' || (map_sha256 + 0) || ':' || frame_left, ' ' ORDER BY place) FROM found_persons";
        let edits = "SELECT group_concat(asset_id || state || settings, ' ' ORDER BY asset_id) FROM edits";
        let broken = conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| row.get(0));
        assert_eq!(broken, Ok(0), "every row leads to one that is there");
        [maps, findings, persons, edits].map(|rows| conn.query_row(rows, [], |row| row.get(0)).expect("rows"))
    }

    #[test]
    fn a_photo_keeps_every_kind_of_map_when_those_of_everyone_come_and_go_and_its_edit_stays_as_it_is() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_everyone_in_photos")).expect("listed")
                + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 3); \
             INSERT INTO subject_maps (asset_id, kind, sha256, content) \
               VALUES ('a', 'subject', printf('%064d', 1), x'01'), ('a', 'sky', printf('%064d', 2), x'02'), \
                 ('a', 'person', printf('%064d', 3), x'03'), ('a', 'person', printf('%064d', 4), x'04'); \
             INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
               VALUES ('a', 'subject', 'm', 's', printf('%064d', 1)), ('a', 'sky', 'm', 's', printf('%064d', 2)), \
                 ('a', 'person', 'm', 's', NULL); \
             INSERT INTO found_persons (asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height) \
               VALUES ('a', 0, printf('%064d', 4), 0.25, 0, 1, 1), ('a', 1, printf('%064d', 3), 0.5, 0, 1, 1); \
             INSERT INTO edits (asset_id, settings, state) VALUES ('a', '{\"masks\":[{\"subject\":{\"map\":\"3\",\"kind\":\"person\"}}]}', 'pending');",
        )
        .expect("a photo with maps and an edit");
        let before = (rows(&conn, after - 1), found_in_photos(&conn));
        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(found_in_photos(&conn), before.1);
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!((rows(&conn, after - 1), found_in_photos(&conn)), before);
        assert_eq!(schema(&conn), schema(&database_at(after - 1)));

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        conn.execute_batch(
            "INSERT INTO subject_maps (asset_id, kind, sha256, content) \
               VALUES ('a', 'everyone', printf('%064d', 5), x'05'), ('a', 'everyone', printf('%064d', 1), x'01'); \
             INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256) \
               VALUES ('a', 'everyone', 'm', 's', printf('%064d', 5)); \
             INSERT INTO edits (asset_id, settings, state) VALUES ('b', '{\"masks\":[{\"subject\":{\"map\":\"5\",\"kind\":\"everyone\"}}]}', 'pending');",
        )
        .expect("everyone");
        let person = "UPDATE subject_findings SET map_sha256 = printf('%064d', 3) WHERE kind = ?1";
        conn.execute(person, ["everyone"]).expect_err("that is one of them");
        conn.execute(person, ["person"]).expect_err("a photo may have several");
        let [maps, _, persons, edits] = found_in_photos(&conn);
        assert_eq!(maps, "everyone101 everyone505 person303 person404 sky202 subject101");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let left = found_in_photos(&conn);
        assert_eq!(left[0], "person303 person404 sky202 subject101 subject505", "an edit may name it");
        assert_eq!([&left[1], &left[2], &left[3]], [&before.1[1], &persons, &edits]);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up once more");
        assert_eq!(found_in_photos(&conn), left);
    }

    #[test]
    fn photos_from_before_collections_wait_to_be_looked_at() {
        let mut conn = database_at(41);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'video', 1, 0, 3); \
             INSERT INTO navigation_hidden (user_id, entry) VALUES ('u', 'places');",
        )
        .expect("a library");
        let before = rows(&conn, 41);

        migrate_to(&mut conn, MIGRATIONS, 42).expect("up");
        let pending = "SELECT group_concat(asset_id || attempts, ' ' ORDER BY asset_id) FROM asset_traits_pending";
        let pending: String = conn.query_row(pending, [], |row| row.get(0)).expect("the pending ones");
        assert_eq!(pending, "a0 b0");
        conn.execute_batch(
            "INSERT INTO asset_traits (trait, asset_id) VALUES ('selfie', 'a'); \
             INSERT INTO navigation_hidden (user_id, entry) VALUES ('u', 'collections');",
        )
        .expect("a selfie");

        migrate_to(&mut conn, MIGRATIONS, 41).expect("down");
        assert_eq!(rows(&conn, 41), before, "a server from before does not know the entry");
    }

    #[test]
    fn what_photos_are_survives_a_server_that_recognises_what_they_show_and_back() {
        let mut conn = database_at(42);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 3); \
             INSERT INTO asset_traits (trait, asset_id) VALUES ('selfie', 'a'), ('raw', 'a'), ('screenshot', 'b');",
        )
        .expect("a library");
        let before = rows(&conn, 42);

        migrate_to(&mut conn, MIGRATIONS, 43).expect("up");
        let traits = "SELECT group_concat(trait || ' ' || asset_id, ', ' ORDER BY trait) FROM asset_traits";
        let kept: String = conn.query_row(traits, [], |row| row.get(0)).expect("traits");
        assert_eq!(kept, "raw a, screenshot b, selfie a");
        conn.execute_batch(
            "INSERT INTO asset_traits (trait, asset_id) \
               VALUES ('receipt', 'a'), ('document', 'b'), ('handwriting', 'b'), ('illustration', 'b'), ('qr_code', 'b'); \
             INSERT INTO photo_contents (asset_id, model, document, receipt, handwriting, illustration) \
               VALUES ('a', 'm', 0, 1, 0, 0); \
             INSERT INTO content_choices (asset_id, content, belongs) VALUES ('b', 'document', 1); \
             INSERT INTO photo_codes (asset_id, model, codes) VALUES ('b', 'm', '[]');",
        )
        .expect("what they show");

        migrate_to(&mut conn, MIGRATIONS, 42).expect("down");
        assert_eq!(rows(&conn, 42), before);
        migrate_to(&mut conn, MIGRATIONS, 43).expect("up again");
        let kept: String = conn.query_row(traits, [], |row| row.get(0)).expect("traits");
        assert_eq!(kept, "raw a, screenshot b, selfie a");
        conn.execute("DELETE FROM assets WHERE id = 'a'", []).expect("deleted with its traits");
        let kept: String = conn.query_row(traits, [], |row| row.get(0)).expect("traits");
        assert_eq!(kept, "screenshot b");
    }

    #[test]
    fn a_library_from_before_people_goes_to_them_and_back_unchanged() {
        let mut conn = database_at(22);
        conn.execute_batch(&format!(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO blobs (sha256, size, created_at) VALUES ('{sha256}', 10, 0); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO resources (id, asset_id, role, blob_sha256, kind, metadata, metadata_version, created_at, \
                 clip_offset, clip_length) \
               VALUES ('r', 'a', 'photo', '{sha256}', 'image', '{{}}', 1, 0, 4, 6); \
             UPDATE assets SET primary_resource_id = 'r'; UPDATE settings SET smart_search_enabled = 0;",
            sha256 = "b".repeat(64),
        ))
        .expect("a library with a motion photo");
        let before = rows(&conn, 22);

        migrate_to(&mut conn, MIGRATIONS, 23).expect("up");
        let state = "SELECT faces_enabled || ' ' || smart_search_enabled || ' ' || people_seq FROM settings, libraries";
        let state: String = conn.query_row(state, [], |row| row.get(0)).expect("the settings");
        assert_eq!(state, "0 0 0", "faces are off, and nothing else changed");
        conn.execute_batch(
            "UPDATE settings SET faces_enabled = 1, faces_licence_accepted_at = 5, faces_licence_accepted_by = 'u'; \
             INSERT INTO people (id, library_id, name, cover_face_id, created_at, seq) \
               VALUES ('p', 'l', 'Ben', 'f', 0, 3), ('q', 'l', NULL, NULL, 0, 3); \
             INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
                 vector, person_id, by_hand, suggested_person_id, created_at, seq) \
               VALUES ('f', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', x'01', 'p', 1, NULL, 0, 3), \
                 ('g', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', x'01', NULL, 0, 'q', 0, 3); \
             INSERT INTO face_scans (asset_id, model, created_at) VALUES ('a', 'm', 0); \
             INSERT INTO face_rejections (face_id, person_id) VALUES ('g', 'p'); \
             INSERT INTO face_former_people (face_id, person_id, by_hand) VALUES ('f', 'q', 1); \
             INSERT INTO people_apart (person_id, other_id) VALUES ('p', 'q'); \
             INSERT INTO people_alike (person_id, other_id, similarity) VALUES ('p', 'q', 0.6); \
             UPDATE libraries SET people_seq = 3;",
        )
        .expect("people");

        migrate_to(&mut conn, MIGRATIONS, 22).expect("down");
        assert_eq!(rows(&conn, 22), before);
        assert_eq!(schema(&conn), schema(&database_at(22)));
        migrate_to(&mut conn, MIGRATIONS, 23).expect("up again");
    }

    #[test]
    fn faces_get_frames_users_drew_and_go_back_to_be_looked_for_again() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_drawn_faces")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO people (id, library_id, name, created_at, seq) VALUES ('p', 'l', 'Ben', 0, 3); \
             INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
                 vector, person_id, by_hand, created_at, seq) \
               VALUES ('f', 'a', 'l', 0, 0, 1, 1, 90, 1, 20, 'm', x'01', 'p', 1, 0, 3); \
             INSERT INTO face_scans (asset_id, model, created_at) VALUES ('a', 'm', 0), ('b', 'm', 0);",
        )
        .expect("a face");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(conn.query_row("SELECT drawn FROM faces", [], |row| row.get(0)), Ok(0));
        assert!(conn.execute("UPDATE faces SET model = ''", []).is_err(), "somebody found every face");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        conn.execute_batch(
            "INSERT INTO dismissed_faces (id, asset_id, \"left\", top, width, height, pixels, score, clarity, model, \
               drawn, created_at) VALUES ('g', 'a', 0, 0, 1, 1, 1, 1, 1, 'm', 0, 0); \
             UPDATE faces SET drawn = 1, model = '';",
        )
        .expect("frames");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let kept =
            "SELECT (SELECT group_concat(id) FROM faces) || ' ' || (SELECT group_concat(asset_id) FROM face_scans)";
        assert_eq!(conn.query_row(kept, [], |row| row.get::<_, String>(0)).expect("rows"), "f b");
    }

    #[test]
    fn album_entries_become_their_owners_and_stay_on_the_way_down() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_shared_albums")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1), ('v', 'ben', 'Ben', 'x', 0, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2), ('b', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO albums (id, user_id, name, created_at, seq) VALUES ('t', 'u', 'Trip', 0, 3); \
             INSERT INTO album_links (id, album_id, token_hash, allow_downloads, created_at) \
               VALUES ('k', 't', x'00', 0, 0); \
             INSERT INTO album_assets (album_id, asset_id, added_at, seq) VALUES ('t', 'a', 7, 4);",
        )
        .expect("an album");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let entry = "SELECT concat_ws(' ', album_id, asset_id, added_at, added_by, downloads, seq) FROM album_assets";
        assert_eq!(conn.query_row(entry, [], |row| row.get::<_, String>(0)).expect("the entry"), "t a 7 u 1 4");
        assert_eq!(conn.query_row("SELECT allow_downloads FROM albums", [], |row| row.get(0)), Ok(0));
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        let refused = [
            "INSERT INTO album_members (album_id, user_id, role, added_at) VALUES ('t', 'v', 'owner', 0)",
            "INSERT INTO album_members (album_id, user_id, role, added_at, notice_seen_at) VALUES ('t', 'v', 'viewer', 0, 1)",
            "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) VALUES ('t', 'b', 0, 'x', 1, 5)",
        ];
        for sql in refused {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        conn.execute_batch(
            "INSERT INTO album_members (album_id, user_id, role, added_at) VALUES ('t', 'v', 'contributor', 0); \
             INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
               VALUES ('t', 'b', 8, 'v', 0, 5);",
        )
        .expect("a member");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let kept = "SELECT group_concat(asset_id) FROM album_assets";
        assert_eq!(conn.query_row(kept, [], |row| row.get::<_, String>(0)).expect("entries"), "a,b");
    }

    #[test]
    fn smart_albums_go_with_their_criteria_on_the_way_down() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_smart_albums")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1), ('v', 'ben', 'Ben', 'x', 0, 0, 1); \
             INSERT INTO albums (id, user_id, name, created_at, seq) VALUES ('t', 'u', 'Trip', 0, 3); \
             INSERT INTO album_members (album_id, user_id, role, added_at) VALUES ('t', 'v', 'viewer', 0); \
             INSERT INTO album_links (id, album_id, token_hash, allow_downloads, created_at) \
               VALUES ('k', 't', x'00', 0, 0);",
        )
        .expect("an album");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        for sql in [
            "UPDATE albums SET rule = 'people'",
            "INSERT INTO person_successors (person_id, successor_id) VALUES ('p', 'p')",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        conn.execute_batch(
            "INSERT INTO albums (id, user_id, name, created_at, seq, rule) VALUES ('s', 'u', 'Smart', 0, 4, '{}'); \
             INSERT INTO album_members (album_id, user_id, role, added_at) VALUES ('s', 'v', 'viewer', 0); \
             INSERT INTO album_links (id, album_id, token_hash, allow_downloads, created_at) \
               VALUES ('l', 's', x'01', 0, 0); \
             INSERT INTO album_link_grants (link_id, token_hash, expires_at) VALUES ('l', x'02', 9); \
             INSERT INTO person_successors (person_id, successor_id) VALUES ('p', 'q');",
        )
        .expect("a smart album");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
    }

    #[test]
    fn a_chosen_cover_goes_with_its_photo_and_on_the_way_down() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_album_covers")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO albums (id, user_id, name, created_at, seq) VALUES ('t', 'u', 'Trip', 0, 3);",
        )
        .expect("an album");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        conn.execute("UPDATE albums SET cover_id = 'a'", []).expect("a cover");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        conn.execute("UPDATE albums SET cover_id = 'a'", []).expect("a cover");
        conn.execute("DELETE FROM assets", []).expect("deleted");
        assert_eq!(conn.query_row("SELECT cover_id FROM albums", [], |row| row.get::<_, Option<String>>(0)), Ok(None));
    }

    #[test]
    fn what_is_there_already_is_found_after_going_up_and_down() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_search_words")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, caption) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2, 'Käse'), ('b', 'l', 'u', 'image', 1, 0, 3, NULL); \
             INSERT INTO blobs (sha256, size, created_at) VALUES (printf('%064d', 1), 1, 0), (printf('%064d', 2), 1, 0); \
             INSERT INTO resources (id, asset_id, blob_sha256, role, original_filename, camera_model, created_at) \
               VALUES ('r', 'a', printf('%064d', 1), 'photo', 'IMG_1.JPG', 'X-T5', 0), \
                      ('s', 'a', printf('%064d', 2), 'sidecar', 'secret.xmp', NULL, 0); \
             INSERT INTO photo_texts (asset_id, model, lines, words, joined, created_at) \
               VALUES ('b', 'm', '[]', 'latte', '', 0);",
        )
        .expect("two assets");
        let hits = |conn: &Connection, index: &str, word: &str| -> i64 {
            let sql = format!("SELECT count(*) FROM {index} WHERE {index} MATCH ?1");
            conn.query_row(&sql, [word], |row| row.get(0)).expect("hits")
        };

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        for word in ["kase", "\"img 1\"", "img1jpg", "xt5", "latte"] {
            assert_eq!(hits(&conn, "search_index", word), 1, "{word}");
        }
        assert_eq!(hits(&conn, "search_index", "secret"), 0);
        conn.execute_batch("INSERT INTO search_index (search_index, rank) VALUES ('integrity-check', 1)")
            .expect("sound");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!((hits(&conn, "photo_words", "latte"), hits(&conn, "photo_words", "kase")), (1, 0));
        conn.execute("DELETE FROM photo_texts", []).expect("deleted");
        assert_eq!(hits(&conn, "photo_words", "latte"), 0);
    }

    #[test]
    fn imports_and_keywords_go_through_the_version_with_sidecars_and_back_unchanged() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_sidecars")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, caption) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2, 'Käse'); \
             INSERT INTO asset_keywords (asset_id, key, name, belongs) VALUES ('a', 'see', 'See', 1), ('a', 'zoo', 'Zoo', 0); \
             INSERT INTO imports (id, user_id, state, created_at, changed_at) VALUES ('i', 'u', 'paused', 0, 0); \
             INSERT INTO import_files (id, import_id, kind, name, length, received, state, created_at) \
               VALUES ('f', 'i', 'folder', '', 0, 0, 'scanned', 0); \
             INSERT INTO import_entries (id, import_id, file_id, position, path, raw_path, directory, name, kind, size, \
                 modified_at, sha256, facts, dated, known, same_as, part_of, part_role, outcome, reason, asset_id) \
               VALUES (5, 'i', 'f', 0, 'a/1.jpg', x'00', 'a', '1.jpg', 'photo', 7, 8, 'x', '{}', 1, 'present', NULL, NULL, \
                   NULL, 'present', 'dateDiffers', 'a'), \
                 (6, 'i', 'f', 1, 'a/1.mov', NULL, 'a', '1.mov', 'video', 7, 8, 'y', NULL, 0, NULL, 5, 5, 'motion', NULL, \
                   NULL, NULL), \
                 (7, 'i', 'f', 2, 'a/1.jpg.json', NULL, 'a', '1.jpg.json', 'sidecar', 7, 8, NULL, '{}', NULL, NULL, NULL, \
                   NULL, NULL, NULL, NULL, NULL);",
        )
        .expect("an import");
        let kept = |conn: &Connection| -> Vec<_> {
            rows(conn, after - 1).into_iter().filter(|(table, _)| !table.starts_with("search_index_")).collect()
        };
        let before = kept(&conn);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let by_hand = "SELECT group_concat(key || chosen, ' ' ORDER BY key) FROM asset_keywords";
        assert_eq!(conn.query_row(by_hand, [], |row| row.get::<_, String>(0)).expect("keywords"), "see1 zoo1");
        conn.execute_batch(
            "INSERT INTO import_entries (id, import_id, file_id, position, path, directory, name, kind, size, sha256, beside, \
                 part_of, part_role, outcome, reason, asset_id, told) \
               VALUES (8, 'i', 'f', 3, 'a/1.xmp', 'a', '1.xmp', 'xmp', 7, 'z', 'jpg', 5, 'xmp', 'extended', NULL, 'a', 1), \
                 (9, 'i', 'f', 4, 'a/2.xmp', 'a', '2.xmp', 'xmp', 7, 'z', NULL, NULL, NULL, NULL, NULL, NULL, 0); \
             INSERT INTO caption_origins (asset_id, chosen) VALUES ('a', 1); \
             INSERT INTO blobs (sha256, size, created_at) VALUES (printf('%064d', 1), 1, 0); \
             INSERT INTO resources (id, asset_id, blob_sha256, role, created_at) \
               VALUES ('r', 'a', printf('%064d', 1), 'sidecar', 0); \
             INSERT INTO sidecars (resource_id, written_at, rating, keywords, caption) VALUES ('r', 0, 0, '[]', NULL);",
        )
        .expect("what a sidecar needs");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let passed_over = "SELECT group_concat(concat_ws(' ', id, kind, outcome, reason, part_of, asset_id), ', ') \
                           FROM import_entries WHERE id > 7";
        assert_eq!(
            conn.query_row(passed_over, [], |row| row.get::<_, String>(0)).expect("entries"),
            "8 other skipped notMedia, 9 other skipped notMedia"
        );
        conn.execute_batch("DELETE FROM import_entries WHERE id > 7; DELETE FROM resources; DELETE FROM blobs")
            .expect("deleted");
        assert_eq!(kept(&conn), before);
        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        conn.execute("DELETE FROM assets", []).expect("deleted");
    }

    #[test]
    fn keywords_are_found_and_go_on_the_way_down_with_the_rules_that_name_them() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_labels")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            r#"INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq)
                 VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1);
               INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1);
               INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, caption)
                 VALUES ('a', 'l', 'u', 'image', 1, 0, 2, 'Käse'), ('b', 'l', 'u', 'image', 1, 0, 3, NULL);
               INSERT INTO albums (id, user_id, name, created_at, seq, rule) VALUES
                 ('s', 'u', 'Before', 0, 4, '{"version":2,"scope":"all","albums":[],"collection":"selfies"}');"#,
        )
        .expect("a library");
        // How the index splits its entries is up to its history.
        let kept = |conn: &Connection| -> Vec<_> {
            rows(conn, after - 1).into_iter().filter(|(table, _)| !table.starts_with("search_index_")).collect()
        };
        let before = kept(&conn);
        let hits = |conn: &Connection, word: &str| -> i64 {
            let sql = "SELECT count(*) FROM search_index WHERE search_index MATCH ?1";
            conn.query_row(sql, [word], |row| row.get(0)).expect("hits")
        };

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let pending = "SELECT group_concat(asset_id ORDER BY asset_id) FROM asset_labels_pending";
        assert_eq!(conn.query_row(pending, [], |row| row.get::<_, String>(0)).expect("the pending ones"), "a,b");
        for sql in [
            "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES ('a', 0, 0)",
            "INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES ('a', 6, 1)",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        conn.execute_batch(
            r#"INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES ('a', 5, 0);
               INSERT INTO asset_keywords (asset_id, key, name, belongs)
                 VALUES ('a', 'zoo', 'Zoo', 1), ('b', 'see', 'See', 1), ('b', 'zoo', 'Zoo', 0);
               INSERT INTO albums (id, user_id, name, created_at, seq, rule) VALUES
                 ('t', 'u', 'Stars', 0, 4, '{"version":3,"scope":"all","albums":[],"rating":4,"keywords":["Zoo"]}'),
                 ('v', 'u', 'Both', 0, 4,
                   '{"version":3,"scope":"all","albums":["x"],"collection":"selfies","keywords":["Zoo"]}');"#,
        )
        .expect("labels");
        for (word, count) in [("kase", 1), ("zoo", 1), ("see", 1)] {
            assert_eq!(hits(&conn, word), count, "{word}");
        }
        conn.execute("DELETE FROM asset_keywords WHERE asset_id = 'b'", []).expect("deleted");
        assert_eq!(hits(&conn, "see"), 0);

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        for (word, count) in [("kase", 1), ("zoo", 0)] {
            assert_eq!(hits(&conn, word), count, "{word}");
        }
        let rules = "SELECT group_concat(rule, ' ' ORDER BY id) FROM albums WHERE id IN ('t', 'v')";
        let nobodys = r#""albums":["00000000-0000-0000-0000-000000000000"]"#;
        assert_eq!(
            conn.query_row(rules, [], |row| row.get::<_, String>(0)).expect("rules"),
            format!(
                r#"{{"version":1,"scope":"all",{nobodys}}} {{"version":2,"scope":"all",{nobodys},"collection":"selfies"}}"#
            ),
            "a server from before shows nothing in them rather than too much"
        );
        conn.execute("DELETE FROM albums WHERE id IN ('t', 'v')", []).expect("deleted");
        assert_eq!(kept(&conn), before);
        conn.execute_batch("INSERT INTO search_index (search_index, rank) VALUES ('integrity-check', 1)")
            .expect("sound");
        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
    }

    #[test]
    fn processes_that_start_at_once_migrate_a_new_database_together() {
        for _ in 0..5 {
            let directory = tempfile::tempdir().expect("a directory");
            let path = directory.path().join("elea.db");
            let start = Barrier::new(4);
            thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        start.wait();
                        Store::open(&path).expect("open");
                    });
                }
            });
            let conn = Connection::open(&path).expect("open");
            assert_eq!(schema(&conn), schema(&database_at(MIGRATIONS.len())));
            assert_eq!(version(&conn).expect("version"), MIGRATIONS.len());
        }
    }

    #[test]
    fn waits_for_a_migration_of_another_process_longer_than_for_a_write() {
        let directory = tempfile::tempdir().expect("a directory");
        let path = directory.path().join("elea.db");
        let mut other = Connection::open(&path).expect("open");
        enter_wal(&other).expect("WAL");
        let held = other.transaction_with_behavior(TransactionBehavior::Immediate).expect("the lock");
        let store = thread::scope(|scope| {
            let opening = scope.spawn(|| Store::open(&path));
            thread::sleep(BUSY_TIMEOUT + Duration::from_millis(500));
            drop(held);
            opening.join().expect("no panic")
        });
        let timeout = store.expect("open").exclusively(|conn| {
            conn.pragma_query_value(None, "busy_timeout", |row| row.get::<_, u32>(0)).expect("the timeout")
        });
        assert_eq!(u128::from(timeout), BUSY_TIMEOUT.as_millis(), "only for the migration");
    }

    #[test]
    fn refuses_a_database_from_a_newer_server() {
        let mut conn = database_at(MIGRATIONS.len());
        conn.execute_batch(&format!("PRAGMA user_version = {}", MIGRATIONS.len() + 1)).expect("set version");

        let result = migrate_to(&mut conn, MIGRATIONS, MIGRATIONS.len());

        assert!(matches!(result, Err(Error::SchemaTooNew { found, latest }) if found == latest + 1));
    }

    #[test]
    fn the_schema_allows_one_shared_library_and_one_personal_library_per_user() {
        let conn = database_at(MIGRATIONS.len());
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'u', 'U', 'hash', 0, 0, 1)",
        )
        .expect("user");
        let insert = |id: &str, kind: &str, owner: Option<&str>, name: Option<&str>| {
            conn.execute(
                "INSERT INTO libraries (id, kind, owner_id, name, created_at, seq) VALUES (?1, ?2, ?3, ?4, 0, 1)",
                (id, kind, owner, name),
            )
        };

        assert!(insert("p1", "personal", Some("u"), None).is_ok());
        assert!(insert("p2", "personal", Some("u"), None).is_err(), "a second personal library");
        assert!(insert("p3", "personal", None, None).is_err(), "a personal library without owner");
        assert!(insert("p4", "personal", Some("u"), Some("Name")).is_err(), "a personal library with a name");
        assert!(insert("s1", "shared", None, Some("Family")).is_ok());
        assert!(insert("s2", "shared", None, Some("Other")).is_err(), "a second shared library");
        assert!(insert("s3", "other", None, Some("Other")).is_err(), "an unknown kind");
    }

    #[test]
    fn the_schema_keeps_keys_unique_and_assets_consistent() {
        let conn = database_at(MIGRATIONS.len());
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'u', 'U', 'hash', 0, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
             VALUES ('a', 'l', 'u', 'image', 0, 0, 1), ('b', 'l', 'u', 'image', 0, 0, 1);",
        )
        .expect("rows");
        let key = |asset: &str| {
            conn.execute(
                "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES ('cloud', 'u', 'k', ?1, 0)",
                [asset],
            )
        };
        let blob = |sha: &str| conn.execute("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [sha]);
        let asset = |sql: &str| conn.execute(sql, []);

        assert!(key("a").is_ok());
        assert!(key("b").is_err(), "a key names one asset");
        assert!(blob(&"0".repeat(64)).is_ok());
        assert!(blob(&"A".repeat(64)).is_err(), "upper-case hex");
        assert!(blob("00").is_err(), "a short hash");
        assert!(asset("UPDATE assets SET trashed_at = 1 WHERE id = 'a'").is_err(), "trashed without a user");
        assert!(asset("UPDATE assets SET captured_local = 1 WHERE id = 'a'").is_err(), "a time without its source");
        assert!(asset("UPDATE assets SET kind = 'audio' WHERE id = 'a'").is_err(), "an unknown kind");
    }

    #[test]
    fn the_oidc_down_migration_refuses_while_an_account_has_no_password_and_says_why() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_oidc")).expect("listed") + 1;
        let mut conn = database_at(after);
        conn.execute(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u1', 'anna', 'Anna', NULL, 0, 0, 1)",
            [],
        )
        .expect("an account without a password");

        let refused = migrate_to(&mut conn, MIGRATIONS, after - 1).expect_err("refused");

        assert!(
            refused.to_string().contains("some accounts have no password; each must set one before this downgrade"),
            "{refused}"
        );
        assert_eq!(version(&conn).expect("version"), after);
        conn.execute("UPDATE users SET password_hash = 'hash'", []).expect("a password");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("downgraded once every account has a password");
        let kept: String = conn.query_row("SELECT username FROM users", [], |row| row.get(0)).expect("the account");
        assert_eq!(kept, "anna");
    }

    #[test]
    fn a_downgrade_refuses_while_photos_are_hidden_and_says_why() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_hidden")).expect("listed") + 1;
        let mut conn = database_at(after);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('a', 'l', 'u', 'image', 1, 0, 2); \
             INSERT INTO library_members (library_id, user_id, created_at, seq) VALUES ('l', 'u', 0, 1); \
             INSERT INTO libraries (id, kind, name, created_at, seq) VALUES ('left', 'shared', 'Home', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('b', 'left', 'u', 'image', 1, 0, 2); \
             INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) \
               VALUES ('u', 'a', 'c', 0, 3), ('u', 'b', 'c', 0, 3);",
        )
        .expect("a hidden photo");

        let refused = migrate_to(&mut conn, MIGRATIONS, after - 1).expect_err("refused");

        assert!(refused.to_string().contains("some users have hidden photos; each must unhide theirs"), "{refused}");
        assert_eq!(version(&conn).expect("version"), after);
        conn.execute("DELETE FROM hidden_assets WHERE asset_id = 'a'", []).expect("shown again");
        migrate_to(&mut conn, MIGRATIONS, after - 1)
            .expect("downgraded, for what is in a library they left cannot be shown");
        assert_eq!(
            conn.query_row("SELECT archived FROM assets", [], |row| row.get(0)),
            Ok(0),
            "the photo is as before"
        );
    }

    #[test]
    fn corrections_keep_locations_taken_over_and_go_back_to_the_files_on_the_way_down() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_corrections")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'u', 'U', 'hash', 0, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, place_checked, \
               latitude, longitude) \
             VALUES ('merged', 'l', 'u', 'image', 0, 0, 1, 1, 47.5, 7.5), ('plain', 'l', 'u', 'image', 0, 0, 1, 1, NULL, NULL);",
        )
        .expect("rows");
        let text = |conn: &Connection, sql: &str| conn.query_row(sql, [], |row| row.get::<_, String>(0)).expect("text");

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(text(&conn, "SELECT group_concat(id) FROM assets WHERE location_fixed = 1"), "merged");
        conn.execute_batch(
            "UPDATE assets SET location_fixed = 1 WHERE id = 'plain'; \
             INSERT INTO commands (id, user_id, kind, payload_sha256, result, applied_at) \
             VALUES ('c', 'u', 'removeLocation', 'h', '{}', 0); \
             INSERT INTO replaced_corrections (command_id, asset_id, field, seq, fixed) \
             VALUES ('c', 'plain', 'location', 1, 0);",
        )
        .expect("a removed location");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(text(&conn, "SELECT id FROM assets WHERE latitude = 47.5 AND place_checked = 1"), "merged");
        assert_eq!(
            text(&conn, "SELECT id FROM assets WHERE place_checked = 0"),
            "plain",
            "looked up from its file again"
        );
    }

    #[test]
    fn edits_go_on_the_way_down_and_clients_hear_of_the_photos_that_had_one() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_edits")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'u', 'U', 'hash', 0, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, width, height) \
             VALUES ('edited', 'l', 'u', 'image', 0, 0, 1, 40, 30), ('plain', 'l', 'u', 'image', 0, 0, 1, 40, 30); \
             UPDATE sequence SET value = 7;",
        )
        .expect("rows");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(rows(&conn, after - 1), before, "nothing changes on the way up");
        let refused = [
            "INSERT INTO edits (asset_id, settings, state) VALUES ('edited', '{', 'pending')",
            "INSERT INTO edits (asset_id, settings, state) VALUES ('edited', '{}', 'done')",
            "INSERT INTO edits (asset_id, settings, state) VALUES ('edited', '{}', 'ready')",
            "INSERT INTO edits (asset_id, settings, state, rendering_id) VALUES ('edited', '{}', 'pending', 'r')",
            "INSERT INTO edits (asset_id, settings, state, width) VALUES ('edited', '{}', 'pending', 4)",
        ];
        for sql in refused {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        conn.execute("INSERT INTO edits (asset_id, settings, state) VALUES ('edited', '{}', 'pending')", [])
            .expect("an edit");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        let seqs: String = conn
            .query_row("SELECT group_concat(id || seq) FROM (SELECT id, seq FROM assets ORDER BY id)", [], |row| {
                row.get(0)
            })
            .expect("text");
        assert_eq!(seqs, "edited8,plain1");
    }

    #[test]
    fn what_is_known_of_earlier_edits_becomes_their_history_and_can_be_undone_after_a_downgrade() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_edit_history")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            r#"INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq)
                 VALUES ('u', 'u', 'U', 'hash', 0, 0, 1), ('v', 'v', 'V', 'hash', 0, 0, 1);
               INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1);
               INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq)
                 VALUES ('a', 'l', 'u', 'image', 0, 0, 1), ('b', 'l', 'u', 'image', 0, 0, 1),
                   ('c', 'l', 'u', 'image', 0, 0, 1), ('d', 'l', 'u', 'image', 0, 0, 1);
               INSERT INTO commands (id, user_id, kind, payload_sha256, result, applied_at)
                 VALUES ('1', 'u', 'setPhotoEdit', 'h', '{}', 10), ('2', 'v', 'turnPhotos', 'h', '{}', 20),
                   ('3', 'u', 'resetPhotoEdit', 'h', '{}', 15), ('4', 'u', 'setPhotoEdit', 'h', '{}', 40);
               INSERT INTO edits (asset_id, settings, state) VALUES ('a', '{"t":4}', 'pending'), ('c', '{"t":9}', 'failed');
               -- b had an edit before what is still known, and the last command left a as it was.
               INSERT INTO replaced_edits (command_id, asset_id, seq, settings)
                 VALUES ('1', 'a', 5, NULL), ('2', 'a', 6, '{"t":1}'), ('3', 'a', 7, '{"t":2}'), ('4', 'a', 8, NULL),
                   ('2', 'b', 6, '{"t":7}'), ('3', 'b', 7, '{"t":8}');"#,
        )
        .expect("rows");
        let replaced = |conn: &Connection| {
            let rows = rows(conn, after - 1);
            let (_, rows) = rows.into_iter().find(|(table, _)| table == "replaced_edits").expect("the table");
            // The order is what counts.
            rows.into_iter()
                .map(|mut row| {
                    row.remove(2);
                    row
                })
                .collect::<Vec<_>>()
        };
        let before = replaced(&conn);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");

        let entries: Vec<String> = conn
            .prepare(
                "SELECT concat_ws(' ', asset_id, ifnull(command_id, '-'), ifnull(user_id, '-'), \
                   iif(asset_id = 'c', '', created_at), action, settings) FROM edit_history ORDER BY id",
            )
            .expect("prepare")
            .query_map([], |row| row.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("entries");
        assert_eq!(
            entries,
            [
                r#"a 1 u 10 edited {"t":1}"#,
                r#"a 2 v 20 turned {"t":2}"#,
                "a 3 u 15 reset",
                r#"a 4 u 40 edited {"t":4}"#,
                r#"b - - 20 edited {"t":7}"#,
                r#"b 2 v 20 turned {"t":8}"#,
                "b 3 u 15 reset",
                r#"c - -  edited {"t":9}"#,
            ]
        );
        for sql in [
            "INSERT INTO edit_history (asset_id, created_at, action) VALUES ('a', 0, 'guessed')",
            "INSERT INTO edit_history (asset_id, created_at, action, steps) VALUES ('a', 0, 'edited', '{}')",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        conn.execute_batch(
            r#"INSERT INTO edit_history (asset_id, command_id, user_id, created_at, action, settings, undone)
                 VALUES ('d', '4', 'u', 50, 'edited', '{"t":5}', 1), ('d', NULL, 'u', 51, 'undone', NULL, 0),
                   ('d', 'forgotten', 'u', 52, 'edited', '{"t":6}', 0);"#,
        )
        .expect("later edits");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(replaced(&conn), before);
    }

    #[test]
    fn edits_keep_their_settings_when_styles_come_and_go() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_edit_styles")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            r#"INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq)
                 VALUES ('u', 'u', 'U', 'hash', 0, 0, 1);
               INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1);
               INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq)
                 VALUES ('a', 'l', 'u', 'image', 0, 0, 1);
               INSERT INTO edits (asset_id, settings, state) VALUES ('a', '{"t":4}', 'pending');
               INSERT INTO edit_history (asset_id, created_at, action, settings, steps)
                 VALUES ('a', 5, 'edited', '{"t":4}', '[]');"#,
        )
        .expect("rows");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");

        for table in ["edits", "edit_history"] {
            let styles: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table} WHERE style IS NOT NULL"), [], |row| row.get(0))
                .expect("a number");
            assert_eq!(styles, 0, "{table}");
            assert!(conn.execute(&format!("UPDATE {table} SET style = '{{'"), []).is_err(), "{table}");
            conn.execute(&format!("UPDATE {table} SET style = '{{}}'"), []).expect("a style");
        }
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
    }

    #[test]
    fn histories_stay_when_versions_come_and_go() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_versions")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            r#"INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq)
                 VALUES ('u', 'u', 'U', 'hash', 0, 0, 1);
               INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1);
               INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq)
                 VALUES ('a', 'l', 'u', 'image', 0, 0, 1), ('b', 'l', 'u', 'image', 0, 0, 1);
               INSERT INTO luts (sha256, content) VALUES (printf('%064d', 5), x'00');
               INSERT INTO edit_history (id, asset_id, command_id, user_id, created_at, action, name, settings, style,
                   steps, undone)
                 VALUES (3, 'a', '1', 'u', 5, 'edited', 'Silver', '{"t":4}', '{}', '[]', 1),
                   (4, 'a', NULL, NULL, 6, 'reset', NULL, NULL, NULL, NULL, 0),
                   (5, 'b', '2', 'u', 7, 'edited', NULL, '{"t":4}', NULL, NULL, 0);
               INSERT INTO edit_history_luts (entry_id, sha256) VALUES (3, printf('%064d', 5));"#,
        )
        .expect("rows");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");

        let named: i64 = conn
            .query_row("SELECT count(*) FROM edit_history WHERE version IS NOT NULL", [], |row| row.get(0))
            .expect("a number");
        assert_eq!(named, 0);
        let name = |entry: i64, name: &str| {
            conn.execute("UPDATE edit_history SET version = ?2 WHERE id = ?1", (entry, name)).is_ok()
        };
        assert_eq!([String::new(), "ß".repeat(81)].map(|odd| name(3, &odd)), [false, false]);
        assert!(name(3, &"ß".repeat(80)), "characters count, not bytes");
        assert!(name(3, "Print") && !name(4, "Print"), "a name is one entry's");
        assert!(name(5, "Print"), "of each photo");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
    }

    #[test]
    fn devices_that_backed_up_before_are_known_to() {
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_backups")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'u', 'U', 'hash', 0, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             INSERT INTO devices (id, token_hash, user_id, name, platform, created_at, last_seen_at) \
             VALUES ('phone', x'01', 'u', 'Phone', 'android', 0, 0), ('desktop', x'02', 'u', 'Desktop', 'linux', 0, 0); \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
             VALUES ('a', 'l', 'u', 'image', 0, 0, 1); \
             INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) \
             VALUES ('device_local', 'phone', '1', 'a', 100), ('device_local', 'phone', '2', 'a', 200), \
               ('device_local', 'phone', '3', 'a', 86401), ('cloud', 'u', '4', 'a', 5);",
        )
        .expect("rows");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let backups = "SELECT group_concat(device_id || ' ' || first_at || ' ' || last_at || ' ' || active_days) \
                       FROM device_backups";
        let backups: String = conn.query_row(backups, [], |row| row.get(0)).expect("a backup");
        assert_eq!(backups, "phone 100 86401 2");
        let age: i64 =
            conn.query_row("SELECT unixepoch() - snapshots_since FROM settings", [], |row| row.get(0)).expect("a time");
        assert!((0..60).contains(&age), "snapshots are due from the upgrade on, not since ever");
        conn.execute_batch(
            "INSERT INTO deleted_files (user_id, sha256, deleted_at) VALUES ('u', printf('%064d', 0), 5); \
             UPDATE users SET deleted_files_forgotten_at = 5; \
             INSERT INTO alerts (id, kind, subject, user_id, level, told_level, created_at) \
             VALUES ('x', 'silent_device', 'phone', 'u', 1, 1, 5); \
             INSERT INTO alerts_seen (alert_id, user_id, seen_at) VALUES ('x', 'u', 6);",
        )
        .expect("rows of the new tables");

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
    }

    /// Assets with files of other sizes than the primary one, whose size they have.
    fn assets_edited_elsewhere(conn: &Connection) {
        // Per asset: what it shows, then per file its role, whether it was read, whether it is a RAW, and its size.
        type File = (&'static str, bool, bool, [Option<i64>; 3]);
        const PHOTO: File = ("photo", true, false, [Some(40), Some(30), None]);
        const RAW: File = ("alternate_photo", true, true, [Some(60), Some(45), None]);
        const ASSETS: [(&str, &str, &str, &[File]); 8] = [
            ("plain", "image", "processed", &[PHOTO, RAW]),
            ("cropped", "image", "processed", &[PHOTO, ("full_size_photo", true, false, [Some(20), Some(20), None])]),
            (
                "twice",
                "image",
                "processed",
                &[
                    ("full_size_photo", true, false, [Some(20), Some(20), None]),
                    ("full_size_photo", true, false, [Some(10), Some(30), None]),
                    PHOTO,
                ],
            ),
            ("unread", "image", "processed", &[PHOTO, ("full_size_photo", false, false, [None, None, None])]),
            ("raw", "image", "raw", &[PHOTO, RAW, ("full_size_photo", true, false, [Some(20), Some(20), None])]),
            (
                "live",
                "image",
                "processed",
                &[PHOTO, ("full_size_paired_video", true, false, [Some(8), Some(6), Some(2000)])],
            ),
            (
                "trimmed",
                "video",
                "processed",
                &[
                    ("video", true, false, [Some(40), Some(30), Some(9000)]),
                    ("full_size_video", true, false, [Some(30), Some(30), Some(2500)]),
                ],
            ),
            ("hidden", "image", "processed", &[("full_size_photo", true, false, [Some(20), Some(20), None])]),
        ];
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             UPDATE sequence SET value = 9;",
        )
        .expect("a library");
        let mut blob = 0;
        for (asset, kind, display, files) in ASSETS {
            conn.execute(
                "INSERT INTO assets (id, library_id, contributor_id, kind, display, camera_photo, created_at, seq) \
                 VALUES (?1, 'l', 'u', ?2, ?3, 0, 0, 5)",
                (asset, kind, display),
            )
            .expect("an asset");
            conn.execute(
                "INSERT INTO duplicate_checks (asset_id, phash, library_id, checked_at) VALUES (?1, 0, 'l', 0)",
                [asset],
            )
            .expect("checked");
            for &(role, is_read, is_raw, [width, height, duration]) in files {
                blob += 1;
                let id = format!("{blob:03}");
                let sha256 = format!("{blob:064}");
                conn.execute("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [&sha256])
                    .expect("a blob");
                conn.execute(
                    "INSERT INTO resources (id, asset_id, blob_sha256, role, kind, metadata, metadata_version, \
                       camera_raw, width, height, duration_ms, created_at) \
                     VALUES (?1, ?2, ?3, ?4, iif(?5, iif(?4 LIKE '%video', 'video', 'image'), NULL), \
                       iif(?5, '{}', NULL), iif(?5, 1, NULL), ?6, ?7, ?8, ?9, 0)",
                    (&id, asset, &sha256, role, is_read, is_raw, width, height, duration),
                )
                .expect("a file");
                if matches!(role, "photo" | "video") {
                    conn.execute(
                        "UPDATE assets SET primary_resource_id = ?1, width = ?2, height = ?3, duration_ms = ?4 \
                         WHERE id = ?5",
                        (&id, width, height, duration, asset),
                    )
                    .expect("the primary file");
                }
            }
        }
    }

    #[test]
    fn assets_get_the_size_of_the_file_they_show_and_only_the_changed_ones_are_told() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_shown_size")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        assets_edited_elsewhere(&conn);
        let sizes = |conn: &Connection| -> Vec<String> {
            let mut statement = conn
                .prepare(
                    "SELECT concat_ws(' ', id, width, height, duration_ms, 'seq', seq, \
                       iif(EXISTS (SELECT 1 FROM duplicate_checks c WHERE c.asset_id = a.id), 'checked', NULL)) \
                     FROM assets a ORDER BY rowid",
                )
                .expect("prepare");
            statement.query_map([], |row| row.get(0)).expect("query").collect::<Result<_, _>>().expect("sizes")
        };

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        assert_eq!(
            sizes(&conn),
            [
                "plain 40 30 seq 5 checked",
                "cropped 20 20 seq 10",
                "twice 10 30 seq 10",
                "unread 40 30 seq 5 checked",
                "raw 60 45 seq 10",
                "live 40 30 seq 5 checked",
                "trimmed 30 30 2500 seq 10",
                "hidden seq 5 checked",
            ]
        );

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(
            sizes(&conn),
            [
                "plain 40 30 seq 5 checked",
                "cropped 40 30 seq 11",
                "twice 40 30 seq 11",
                "unread 40 30 seq 5 checked",
                "raw 40 30 seq 11",
                "live 40 30 seq 5 checked",
                "trimmed 40 30 9000 seq 11",
                "hidden seq 5 checked",
            ]
        );
    }

    #[test]
    fn raws_from_before_keep_their_picture_until_they_are_drawn_anew() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_raw_process")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        assets_edited_elsewhere(&conn);
        conn.execute_batch(
            "INSERT INTO edit_history (asset_id, created_at, action) VALUES ('raw', 0, 'reset'); \
             INSERT INTO edits (asset_id, settings, state) VALUES ('plain', '{}', 'pending'); \
             UPDATE resources SET camera_raw = 1 WHERE asset_id = 'twice'",
        )
        .expect("two edited ones and one more RAW");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");

        conn.execute_batch(
            "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               VALUES ('new', 'l', 'u', 'image', 0, 0, 6)",
        )
        .expect("a photo");
        let plain: String = conn
            .query_row("SELECT group_concat(id, ' ' ORDER BY id) FROM assets WHERE raw_process = 1", [], |row| {
                row.get(0)
            })
            .expect("those from before");
        assert_eq!(plain, "plain raw twice");
        let listed: String = conn
            .query_row("SELECT group_concat(asset_id || ' ' || state) FROM raw_redraws", [], |row| row.get(0))
            .expect("those to be drawn anew");
        assert_eq!(listed, "twice unknown", "nobody edited it");

        conn.execute_batch("DELETE FROM assets WHERE id = 'new'").expect("deleted");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);
    }

    /// The role of a file, whether it is a RAW, and its metadata.
    type File<'a> = (&'a str, bool, &'a str);

    /// Assets with what they show and their files, as a server from before kept them.
    fn assets_with_files(conn: &Connection, assets: &[(&str, &str, &[File])]) {
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES ('l', 'personal', 'u', 0, 1); \
             UPDATE sequence SET value = 9;",
        )
        .expect("a library");
        let mut blob = 0;
        for (asset, display, files) in assets {
            conn.execute(
                "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, display, created_at, seq) \
                 VALUES (?1, 'l', 'u', 'image', 1, ?2, 0, 5)",
                [asset, display],
            )
            .expect("an asset");
            for (index, (role, is_raw, metadata)) in files.iter().enumerate() {
                blob += 1;
                let sha256 = format!("{blob:064x}");
                conn.execute("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 10, 0)", [&sha256])
                    .expect("a blob");
                let told: serde_json::Value = serde_json::from_str(metadata).expect("JSON");
                let stored: Vec<i64> = told["Composite:ImageSize"]
                    .as_str()
                    .expect("a size")
                    .split(' ')
                    .map(|side| side.parse().expect("a side"))
                    .collect();
                let is_turned = matches!(told["IFD0:Orientation"].as_i64(), Some(5..=8))
                    || matches!(told["SubIFD:Orientation"].as_i64(), Some(5..=8));
                let (width, height) = if is_turned { (stored[1], stored[0]) } else { (stored[0], stored[1]) };
                conn.execute(
                    "INSERT INTO resources (id, asset_id, blob_sha256, role, kind, metadata, metadata_version, \
                       camera_raw, width, height, created_at) VALUES (?1, ?2, ?3, ?4, 'image', ?5, 1, ?6, ?7, ?8, 0)",
                    (format!("{asset}{index}"), asset, &sha256, role, metadata, is_raw, width, height),
                )
                .expect("a file");
            }
            conn.execute(
                "UPDATE assets SET primary_resource_id = ?1 || '0', (width, height) = (SELECT width, height \
                   FROM resources r WHERE r.asset_id = ?1 ORDER BY camera_raw <> (display = 'raw'), id LIMIT 1) \
                 WHERE id = ?1",
                [asset],
            )
            .expect("the size");
            conn.execute(
                "INSERT INTO duplicate_checks (asset_id, phash, library_id, checked_at) VALUES (?1, 0, 'l', 0)",
                [asset],
            )
            .expect("checked");
        }
    }

    #[test]
    fn raws_get_the_size_of_their_photo_and_only_the_changed_ones_are_told() {
        const LANDSCAPE: &str =
            r#"{"Composite:ImageSize":"7168 5120","IFD0:Orientation":1,"SubIFD:DefaultCropSize":"7008 4672"}"#;
        const PORTRAIT: &str =
            r#"{"Composite:ImageSize":"7168 5120","IFD0:Orientation":8,"SubIFD:DefaultCropSize":"7008 4672"}"#;
        const JPEG: &str = r#"{"Composite:ImageSize":"6000 4000","IFD0:Orientation":1}"#;
        let raw = |metadata: &'static str| [("photo", true, metadata)];
        let others = [
            ("elsewhere", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"50 30","SubIFD:Orientation":6}"#),
            ("largest", r#"{"Composite:ImageSize":"60 40","IFD0:DefaultCropSize":"0 0","SubIFD1:DefaultCropSize":"9 6","SubIFD:DefaultCropSize":"54 36"}"#),
            ("no_tag", r#"{"Composite:ImageSize":"60 40"}"#),
            ("same", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"60 40"}"#),
            ("too_large", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"40 60"}"#),
            ("zeros", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"0 0"}"#),
            ("words", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"undef undef"}"#),
            ("halves", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"54.5 36"}"#),
            ("three", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":"54 36 1"}"#),
            ("number", r#"{"Composite:ImageSize":"60 40","SubIFD:DefaultCropSize":54}"#),
        ]
        .map(|(asset, metadata)| (asset, raw(metadata)));
        let (landscape, portrait) = (raw(LANDSCAPE), raw(PORTRAIT));
        let pair = [("photo", false, JPEG), ("alternate_photo", true, LANDSCAPE)];
        let mut assets: Vec<(&str, &str, &[File])> = vec![
            ("landscape", "processed", &landscape),
            ("portrait", "processed", &portrait),
            ("trashed", "processed", &landscape),
            ("pair", "processed", &pair),
            ("pair_as_raw", "raw", &pair),
            // Not a RAW, whatever it says.
            ("tiff", "processed", &[("photo", false, LANDSCAPE)]),
        ];
        assets.extend(others.iter().map(|(asset, files)| (*asset, "processed", files.as_slice())));
        let after = MIGRATIONS.iter().position(|migration| migration.name.ends_with("_raw_sizes")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        assets_with_files(&conn, &assets);
        conn.execute_batch("UPDATE assets SET trashed_at = 7, trashed_by = 'u' WHERE id = 'trashed'").expect("trashed");
        let before = rows(&conn, after - 1);
        let sizes = |conn: &Connection| -> Vec<String> {
            let mut statement = conn
                .prepare(
                    "SELECT concat_ws(' ', id, width, height, 'files', (SELECT group_concat(width || ' ' || height, ', ' \
                       ORDER BY id) FROM resources r WHERE r.asset_id = a.id), 'seq', seq, \
                       iif(EXISTS (SELECT 1 FROM duplicate_checks c WHERE c.asset_id = a.id), 'checked', NULL)) \
                     FROM assets a ORDER BY rowid",
                )
                .expect("prepare");
            statement.query_map([], |row| row.get(0)).expect("query").collect::<Result<_, _>>().expect("sizes")
        };

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");

        assert_eq!(
            sizes(&conn),
            [
                "landscape 7008 4672 files 7008 4672 seq 10",
                "portrait 4672 7008 files 4672 7008 seq 10",
                "trashed 7008 4672 files 7008 4672 seq 10",
                "pair 6000 4000 files 6000 4000, 7008 4672 seq 10",
                "pair_as_raw 7008 4672 files 6000 4000, 7008 4672 seq 10",
                "tiff 7168 5120 files 7168 5120 seq 5 checked",
                "elsewhere 30 50 files 30 50 seq 10",
                "largest 54 36 files 54 36 seq 10",
                "no_tag 60 40 files 60 40 seq 5 checked",
                "same 60 40 files 60 40 seq 5 checked",
                "too_large 60 40 files 60 40 seq 5 checked",
                "zeros 60 40 files 60 40 seq 5 checked",
                "words 60 40 files 60 40 seq 5 checked",
                "halves 60 40 files 60 40 seq 5 checked",
                "three 60 40 files 60 40 seq 5 checked",
                "number 60 40 files 60 40 seq 5 checked",
            ]
        );
        // Whatever arrives from now on is read by the parser, which has to come to the same.
        let files: Vec<(String, u32, u32)> = conn
            .prepare("SELECT metadata, width, height FROM resources WHERE camera_raw = 1")
            .expect("prepare")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("files");
        for (metadata, width, height) in files {
            let mut told: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&metadata).expect("JSON");
            told.extend(
                [("File:FileType", "DNG"), ("File:MIMEType", "image/x-adobe-dng")]
                    .map(|(key, value)| (key.to_owned(), value.into())),
            );
            let parsed = elea_media::parse(&told).expect("parsed");
            assert_eq!((parsed.width, parsed.height), (Some(width), Some(height)), "{metadata}");
        }

        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(
            sizes(&conn)[..2],
            ["landscape 7168 5120 files 7168 5120 seq 11", "portrait 5120 7168 files 5120 7168 seq 11"]
        );
        conn.execute_batch(
            "UPDATE assets SET seq = 5; UPDATE sequence SET value = 9; \
             INSERT OR IGNORE INTO duplicate_checks (asset_id, phash, library_id, checked_at) SELECT id, 0, 'l', 0 FROM assets",
        )
        .expect("what a change leaves behind");
        assert_eq!(rows(&conn, after - 1), before, "nothing else changed");
    }

    #[test]
    fn a_failing_migration_leaves_everything_as_it_was() {
        let migrations = [
            Migration { name: "0001_first", up: "CREATE TABLE a (x INTEGER);", down: "DROP TABLE a;" },
            Migration { name: "0002_good", up: "CREATE TABLE b (x INTEGER);", down: "DROP TABLE b;" },
            Migration { name: "0003_bad", up: "CREATE TABLE c (x INTEGER); INSERT INTO nowhere VALUES (1);", down: "" },
        ];
        let mut conn = Connection::open_in_memory().expect("open");
        migrate_to(&mut conn, &migrations, 1).expect("the first");

        let result = migrate_to(&mut conn, &migrations, 3);

        assert!(matches!(result, Err(Error::Migration { name: "0003_bad", .. })));
        assert_eq!(version(&conn).expect("version"), 1);
        let tables: Vec<String> = schema(&conn).into_iter().map(|(_, name, _)| name).collect();
        assert_eq!(tables, ["a"]);
    }

    #[test]
    fn links_from_before_go_on_giving_originals_and_those_without_give_nothing_to_a_server_that_would() {
        let after =
            MIGRATIONS.iter().position(|migration| migration.name.ends_with("_link_originals")).expect("listed") + 1;
        let mut conn = database_at(after - 1);
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
               VALUES ('u', 'anna', 'Anna', 'x', 1, 0, 1); \
             INSERT INTO albums (id, user_id, name, created_at, seq) VALUES ('c', 'u', 'Summer', 0, 2); \
             INSERT INTO album_links (id, album_id, token_hash, allow_downloads, created_at, access) \
               VALUES ('open', 'c', randomblob(32), 1, 0, 'view'), ('shut', 'c', randomblob(32), 0, 0, 'view');",
        )
        .expect("links");
        let before = rows(&conn, after - 1);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up");
        let told = |conn: &Connection, column: &str| -> String {
            let query = format!("SELECT group_concat(id || {column}, ' ' ORDER BY id) FROM album_links");
            conn.query_row(&query, [], |row| row.get(0)).expect("links")
        };
        assert_eq!(told(&conn, "originals"), "open1 shut0");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(rows(&conn, after - 1), before);

        migrate_to(&mut conn, MIGRATIONS, after).expect("up again");
        conn.execute_batch("UPDATE album_links SET originals = 0, allow_downloads = 1").expect("without the place");
        migrate_to(&mut conn, MIGRATIONS, after - 1).expect("down");
        assert_eq!(told(&conn, "allow_downloads"), "open0 shut0", "a server from before would give the originals");
    }
}
