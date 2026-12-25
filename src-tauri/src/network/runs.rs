//! Recherches en cours, pour pouvoir les arrêter.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::Notify;

use crate::error::{AppError, AppResult};

#[derive(Default)]
pub struct Runs(Mutex<HashMap<String, Arc<Notify>>>);

impl Runs {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Notify>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` si la recherche a été arrêtée. Abandonner `work` ferme ses connexions et ses programmes.
    pub async fn run<T>(&self, id: &str, work: impl Future<Output = AppResult<T>>) -> AppResult<Option<T>> {
        let stop = Arc::new(Notify::new());
        {
            let mut entries = self.entries();
            if entries.contains_key(id) {
                return Err(AppError::invalid("Cette recherche est déjà en cours."));
            }
            entries.insert(id.to_owned(), stop.clone());
        }
        let result = tokio::select! {
            result = work => result.map(Some),
            () = stop.notified() => Ok(None),
        };
        self.entries().remove(id);
        result
    }

    /// Sans effet si elle est déjà finie.
    pub fn stop(&self, id: &str) {
        if let Some(stop) = self.entries().get(id) {
            stop.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn une_recherche_s_arrete_a_la_demande() {
        let runs = Arc::new(Runs::default());
        let waiting = {
            let runs = runs.clone();
            tokio::spawn(async move { runs.run("a", std::future::pending::<AppResult<()>>()).await })
        };
        while runs.entries().is_empty() {
            tokio::task::yield_now().await;
        }
        assert!(runs.run("a", async { Ok(()) }).await.is_err());
        runs.stop("a");
        assert!(waiting.await.unwrap().unwrap().is_none());
        assert_eq!(runs.run("a", async { Ok(1) }).await.unwrap(), Some(1));
    }
}
