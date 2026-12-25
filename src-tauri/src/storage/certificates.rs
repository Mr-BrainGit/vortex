use rusqlite::{OptionalExtension, params};

use super::{Database, now};
use crate::error::AppResult;

impl Database {
    /// Empreinte SHA-256 acceptée pour ce serveur, malgré l'avis du système.
    pub fn trusted_certificate(&self, host: &str, port: u16) -> AppResult<Option<String>> {
        Ok(self
            .lock()?
            .query_row(
                "SELECT sha256 FROM trusted_certificate WHERE host = ?1 AND port = ?2",
                params![host, port],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn trust_certificate(&self, host: &str, port: u16, sha256: &str) -> AppResult<()> {
        self.lock()?.execute(
            "INSERT OR REPLACE INTO trusted_certificate (host, port, sha256, accepted_at) VALUES (?1, ?2, ?3, ?4)",
            params![host, port, sha256, now()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_seul_certificat_est_accepte_par_serveur() {
        let db = Database::in_memory().unwrap();
        db.trust_certificate("NAS", 21, "a").unwrap();
        db.trust_certificate("nas", 21, "b").unwrap();
        assert_eq!(db.trusted_certificate("nas", 21).unwrap().as_deref(), Some("b"));
        assert_eq!(db.trusted_certificate("nas", 990).unwrap(), None);
    }
}
