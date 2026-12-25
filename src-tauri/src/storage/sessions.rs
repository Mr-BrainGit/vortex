//! Historique des sessions : début, fin et résultat. Jamais ce qui s'affiche dans le terminal.

use rusqlite::{Connection, params};
use serde::Serialize;
use ts_rs::TS;

use super::{Database, SessionState, new_id, now};
use crate::error::AppResult;

const HISTORY_LIMIT: u32 = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionRecord {
    pub id: String,
    pub connection_id: String,
    pub name: String,
    pub host: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub state: SessionState,
}

/// Une session sans fin au démarrage vient d'un arrêt brutal : elle n'est plus active.
pub(super) fn close_interrupted(connection: &Connection) -> AppResult<usize> {
    let closed = connection.execute(
        "UPDATE session_history SET ended_at = ?1, outcome = 'interrupted' WHERE ended_at IS NULL",
        params![now()],
    )?;
    Ok(closed)
}

impl Database {
    pub fn session_started(&self, connection_id: &str) -> AppResult<String> {
        let id = new_id();
        self.lock()?.execute(
            "INSERT INTO session_history (id, connection_id, started_at) VALUES (?1, ?2, ?3)",
            params![id, connection_id, now()],
        )?;
        Ok(id)
    }

    pub fn session_ended(&self, id: &str, state: SessionState) -> AppResult<()> {
        self.lock()?.execute(
            "UPDATE session_history SET ended_at = ?2, outcome = ?3 WHERE id = ?1 AND ended_at IS NULL",
            params![id, now(), state.outcome()],
        )?;
        Ok(())
    }

    pub fn session_history(&self) -> AppResult<Vec<SessionRecord>> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT s.id, c.id, c.name, c.host, s.started_at, s.ended_at, s.outcome
             FROM session_history s JOIN connection c ON c.id = s.connection_id
             ORDER BY s.started_at DESC, s.id DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map([HISTORY_LIMIT], |row| {
                let outcome: Option<String> = row.get(6)?;
                Ok(SessionRecord {
                    id: row.get(0)?,
                    connection_id: row.get(1)?,
                    name: row.get(2)?,
                    host: row.get(3)?,
                    started_at: row.get(4)?,
                    ended_at: row.get(5)?,
                    state: SessionState::from_outcome(outcome.as_deref()),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Les sessions en cours restent : leur fin doit pouvoir être notée.
    pub fn clear_session_history(&self) -> AppResult<()> {
        self.lock()?.execute("DELETE FROM session_history WHERE ended_at IS NOT NULL", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::connections::sample;

    #[test]
    fn l_historique_garde_le_resultat_et_s_efface_sans_perdre_les_sessions_ouvertes() {
        let db = Database::in_memory().unwrap();
        let connection = db.save_connection(None, sample("web", "h")).unwrap();
        let first = db.session_started(&connection).unwrap();
        db.session_ended(&first, SessionState::Failed).unwrap();
        db.session_ended(&first, SessionState::Closed).unwrap();
        let second = db.session_started(&connection).unwrap();
        // Une connexion supprimée garde son historique.
        db.delete_connections(&[connection]).unwrap();
        let states = |db: &Database| -> Vec<_> {
            db.session_history().unwrap().into_iter().map(|s| (s.id, s.state)).collect()
        };
        assert_eq!(states(&db), [(second.clone(), SessionState::Active), (first, SessionState::Failed)]);
        db.clear_session_history().unwrap();
        assert_eq!(states(&db), [(second, SessionState::Active)]);
    }
}
