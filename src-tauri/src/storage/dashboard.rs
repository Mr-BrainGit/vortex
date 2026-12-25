use rusqlite::{Connection, Row};
use serde::Serialize;
use ts_rs::TS;

use super::{Database, Environment};
use crate::error::AppResult;

const RECENT_LIMIT: u32 = 8;
const FAVORITE_LIMIT: u32 = 8;

/// Dossier de chaque connexion, avec l'environnement hérité du plus proche ancêtre.
const FOLDER_CONTEXT: &str = "WITH RECURSIVE context(id, name, environment) AS (
    SELECT id, name, environment FROM folder WHERE parent_id IS NULL AND deleted_at IS NULL
    UNION ALL
    SELECT f.id, f.name, coalesce(f.environment, c.environment)
    FROM folder f JOIN context c ON f.parent_id = c.id WHERE f.deleted_at IS NULL
)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionState {
    Active,
    Closed,
    Failed,
    Interrupted,
}

impl SessionState {
    pub(super) fn outcome(self) -> Option<&'static str> {
        match self {
            Self::Active => None,
            Self::Closed => Some("closed"),
            Self::Failed => Some("failed"),
            Self::Interrupted => Some("interrupted"),
        }
    }

    /// Une session sans résultat est encore ouverte.
    pub(super) fn from_outcome(outcome: Option<&str>) -> Self {
        match outcome {
            None => Self::Active,
            Some("closed") => Self::Closed,
            Some("failed") => Self::Failed,
            Some(_) => Self::Interrupted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SavedConnection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub folder: Option<String>,
    pub environment: Option<Environment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentConnection {
    pub connection: SavedConnection,
    pub started_at: String,
    pub state: SessionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardSummary {
    pub server_count: u32,
    pub active_session_count: u32,
    pub favorite_count: u32,
    pub recent: Vec<RecentConnection>,
    pub favorites: Vec<SavedConnection>,
}

impl Database {
    pub fn dashboard(&self) -> AppResult<DashboardSummary> {
        let connection = self.lock()?;
        let count = |sql: &str| connection.query_row(sql, [], |row| row.get::<_, u32>(0));
        Ok(DashboardSummary {
            server_count: count("SELECT count(*) FROM connection WHERE deleted_at IS NULL")?,
            active_session_count: count("SELECT count(*) FROM session_history WHERE ended_at IS NULL")?,
            favorite_count: count(
                "SELECT count(*) FROM connection WHERE favorite = 1 AND deleted_at IS NULL",
            )?,
            recent: recent(&connection)?,
            favorites: favorites(&connection)?,
        })
    }
}

fn saved(row: &Row<'_>) -> rusqlite::Result<SavedConnection> {
    Ok(SavedConnection {
        id: row.get(0)?,
        name: row.get(1)?,
        host: row.get(2)?,
        folder: row.get(3)?,
        environment: row.get(4)?,
    })
}

/// La dernière session de chaque connexion, de la plus récente à la plus ancienne.
fn recent(connection: &Connection) -> AppResult<Vec<RecentConnection>> {
    let mut statement = connection.prepare(&format!(
        "{FOLDER_CONTEXT}, last AS (
           SELECT connection_id, started_at, outcome,
                  row_number() OVER (PARTITION BY connection_id ORDER BY started_at DESC, id DESC) AS rank
           FROM session_history
         )
         SELECT c.id, c.name, c.host, x.name, x.environment, last.started_at, last.outcome
         FROM last JOIN connection c ON c.id = last.connection_id
         LEFT JOIN context x ON x.id = c.folder_id
         WHERE last.rank = 1 AND c.deleted_at IS NULL
         ORDER BY last.started_at DESC LIMIT ?1"
    ))?;
    let rows = statement
        .query_map([RECENT_LIMIT], |row| {
            let outcome: Option<String> = row.get(6)?;
            Ok(RecentConnection {
                connection: saved(row)?,
                started_at: row.get(5)?,
                state: SessionState::from_outcome(outcome.as_deref()),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn favorites(connection: &Connection) -> AppResult<Vec<SavedConnection>> {
    let mut statement = connection.prepare(&format!(
        "{FOLDER_CONTEXT}
         SELECT c.id, c.name, c.host, x.name, x.environment
         FROM connection c LEFT JOIN context x ON x.id = c.folder_id
         WHERE c.favorite = 1 AND c.deleted_at IS NULL
         ORDER BY c.name COLLATE NOCASE LIMIT ?1"
    ))?;
    let rows = statement.query_map([FAVORITE_LIMIT], saved)?.collect::<Result<_, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = "'2026-01-01','2026-01-01'";

    #[test]
    fn une_base_neuve_donne_un_tableau_de_bord_vide() {
        let summary = Database::in_memory().unwrap().dashboard().unwrap();
        assert_eq!((summary.server_count, summary.active_session_count, summary.favorite_count), (0, 0, 0));
        assert!(summary.recent.is_empty() && summary.favorites.is_empty());
    }

    #[test]
    fn les_indicateurs_viennent_de_la_base() {
        let db = Database::in_memory().unwrap();
        db.lock()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO folder (id,parent_id,name,environment,created_at,updated_at) VALUES
                   ('p',NULL,'PRODUCTION','production',{D}),('k','p','Kubernetes',NULL,{D});
                 INSERT INTO connection (id,folder_id,name,protocol,host,favorite,created_at,updated_at) VALUES
                   ('1','k','master','ssh','192.0.2.11',1,{D}),('2',NULL,'nas','ssh','192.0.2.9',0,{D}),
                   ('3',NULL,'jamais ouvert','ssh','192.0.2.8',0,{D});
                 INSERT INTO session_history (id,connection_id,started_at,ended_at,outcome) VALUES
                   ('a','1','2026-02-01','2026-02-01','failed'),('b','1','2026-02-03',NULL,NULL),
                   ('c','2','2026-02-02','2026-02-02','closed');"
            ))
            .unwrap();
        let summary = db.dashboard().unwrap();
        assert_eq!((summary.server_count, summary.active_session_count, summary.favorite_count), (3, 1, 1));
        let recent: Vec<_> = summary.recent.iter().map(|r| (r.connection.id.as_str(), r.state)).collect();
        assert_eq!(recent, [("1", SessionState::Active), ("2", SessionState::Closed)]);
        assert_eq!(summary.favorites[0].folder.as_deref(), Some("Kubernetes"));
        assert_eq!(summary.favorites[0].environment, Some(Environment::Production));
    }

    #[test]
    fn une_session_laissee_ouverte_est_marquee_interrompue_au_demarrage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vortex.db");
        Database::open(&path)
            .unwrap()
            .lock()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO connection (id,name,protocol,host,created_at,updated_at) VALUES ('1','n','ssh','h',{D});
                 INSERT INTO session_history (id,connection_id,started_at) VALUES ('a','1','2026-02-01');"
            ))
            .unwrap();
        let summary = Database::open(&path).unwrap().dashboard().unwrap();
        assert_eq!(summary.active_session_count, 0);
        assert_eq!(summary.recent[0].state, SessionState::Interrupted);
    }
}
