//! Migrations numérotées, exécutées en transaction après une copie de sauvegarde.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

use crate::error::{AppError, AppResult, ErrorCode};

/// La version du schéma est la position dans cette liste, à partir de 1.
/// Une migration livrée ne se modifie plus : on en ajoute une nouvelle.
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_fondation.sql"),
    include_str!("../../migrations/0002_sessions.sql"),
    include_str!("../../migrations/0003_coffre.sql"),
    include_str!("../../migrations/0004_certificats.sql"),
];

pub fn run(connection: &mut Connection, path: Option<&Path>) -> AppResult<()> {
    apply(connection, path, MIGRATIONS)
}

fn version(connection: &Connection) -> AppResult<usize> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    usize::try_from(version)
        .map_err(|_| AppError::new(ErrorCode::StorageFailed, "La base locale est illisible."))
}

fn apply(connection: &mut Connection, path: Option<&Path>, scripts: &[&str]) -> AppResult<()> {
    let current = version(connection)?;
    if current > scripts.len() {
        return Err(AppError::new(
            ErrorCode::StorageTooRecent,
            "Cette base a été créée par une version plus récente de Vortex.",
        )
        .action("Installez la dernière version de Vortex.")
        .detail(format!("schéma {current}, pris en charge {}", scripts.len())));
    }
    if current == scripts.len() {
        return Ok(());
    }
    if let Some(path) = path.filter(|_| current > 0) {
        back_up(connection, &backup_path(path, current))?;
    }
    for (script, next) in scripts.iter().zip(1_i64..).skip(current) {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(script)?;
        transaction.pragma_update(None, "user_version", next)?;
        transaction.commit()?;
        tracing::info!(version = next, "migration appliquée");
    }
    Ok(())
}

fn backup_path(path: &Path, version: usize) -> PathBuf {
    path.with_extension(format!("v{version}.bak"))
}

fn back_up(connection: &Connection, target: &Path) -> AppResult<()> {
    if target.exists() {
        std::fs::remove_file(target)?;
    }
    connection.backup("main", target, None::<fn(rusqlite::backup::Progress)>)?;
    super::restrict_to_owner(target, 0o600)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "CREATE TABLE a (x INTEGER) STRICT; INSERT INTO a VALUES (7);";
    const TWO: &str = "ALTER TABLE a ADD COLUMN y INTEGER;";

    fn tables(connection: &Connection) -> i64 {
        connection
            .query_row("SELECT count(*) FROM sqlite_schema WHERE type = 'table'", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn les_migrations_reelles_s_appliquent_une_seule_fois() {
        let mut db = Connection::open_in_memory().unwrap();
        run(&mut db, None).unwrap();
        run(&mut db, None).unwrap();
        assert_eq!(version(&db).unwrap(), MIGRATIONS.len());
    }

    #[test]
    fn une_mise_a_jour_garde_les_donnees_et_cree_une_sauvegarde() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vortex.db");
        let mut db = Connection::open(&path).unwrap();
        apply(&mut db, Some(&path), &[ONE]).unwrap();
        assert!(!dir.path().join("vortex.v1.bak").exists());
        apply(&mut db, Some(&path), &[ONE, TWO]).unwrap();
        let x: i64 = db.query_row("SELECT x FROM a", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 7);
        let backup = Connection::open(dir.path().join("vortex.v1.bak")).unwrap();
        assert_eq!(version(&backup).unwrap(), 1);
        assert_eq!(tables(&backup), 1);
    }

    #[test]
    fn une_migration_en_echec_ne_laisse_rien() {
        let mut db = Connection::open_in_memory().unwrap();
        let broken = "CREATE TABLE b (x INTEGER) STRICT; INSERT INTO absente VALUES (1);";
        assert!(apply(&mut db, None, &[ONE, broken]).is_err());
        assert_eq!(version(&db).unwrap(), 1);
        assert_eq!(tables(&db), 1);
    }

    #[test]
    fn une_base_plus_recente_est_refusee() {
        let mut db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        let error = apply(&mut db, None, &[ONE]).unwrap_err();
        assert_eq!(error.code, ErrorCode::StorageTooRecent);
    }
}
