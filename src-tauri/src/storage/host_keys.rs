//! Clés d'hôte approuvées dans Vortex, au format OpenSSH.

use rusqlite::params;

use super::{Database, now};
use crate::error::AppResult;

pub struct AcceptedHostKey {
    pub public_key: String,
    pub accepted_at: String,
}

impl Database {
    pub fn host_keys(&self, host: &str, port: u16) -> AppResult<Vec<AcceptedHostKey>> {
        let connection = self.lock()?;
        let mut statement = connection
            .prepare("SELECT public_key, accepted_at FROM host_key WHERE host = ?1 AND port = ?2")?;
        let rows = statement
            .query_map(params![host.to_lowercase(), port], |row| {
                Ok(AcceptedHostKey { public_key: row.get(0)?, accepted_at: row.get(1)? })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Une seule clé par serveur : l'approuver remplace celle d'avant.
    pub fn accept_host_key(&self, host: &str, port: u16, public_key: &str) -> AppResult<()> {
        let host = host.to_lowercase();
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        tx.execute("DELETE FROM host_key WHERE host = ?1 AND port = ?2", params![host, port])?;
        tx.execute(
            "INSERT INTO host_key (host, port, public_key, accepted_at) VALUES (?1, ?2, ?3, ?4)",
            params![host, port, public_key, now()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_cle_approuvee_remplace_l_ancienne_pour_ce_port_seulement() {
        let db = Database::in_memory().unwrap();
        db.accept_host_key("Web", 22, "a").unwrap();
        db.accept_host_key("web", 2222, "b").unwrap();
        db.accept_host_key("web", 22, "c").unwrap();
        let keys = |port| -> Vec<_> {
            db.host_keys("WEB", port).unwrap().into_iter().map(|k| k.public_key).collect()
        };
        assert_eq!((keys(22), keys(2222)), (vec!["c".to_owned()], vec!["b".to_owned()]));
    }
}
