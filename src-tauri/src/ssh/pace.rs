//! Temps entre un geste et la réponse du serveur. Une fois la session finie, le journal dit ainsi si une
//! lenteur vient du réseau. Seules des durées sont gardées, jamais ce qui est tapé ou affiché.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const KEPT: usize = 512;

#[derive(Default)]
struct Times {
    asked: Option<Instant>,
    delays: Vec<Duration>,
    next: usize,
}

#[derive(Default)]
pub struct Pace(Mutex<Times>);

impl Pace {
    pub fn asked(&self) {
        let mut times = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        times.asked.get_or_insert_with(Instant::now);
    }

    pub fn answered(&self) {
        let mut times = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(asked) = times.asked.take() else { return };
        let (delay, at) = (asked.elapsed(), times.next % KEPT);
        match times.delays.get_mut(at) {
            Some(old) => *old = delay,
            None => times.delays.push(delay),
        }
        times.next += 1;
    }

    /// Délai habituel, puis celui que seule une réponse sur vingt dépasse.
    fn summary(&self) -> Option<(Duration, Duration)> {
        let mut delays = self.0.lock().unwrap_or_else(PoisonError::into_inner).delays.clone();
        delays.sort_unstable();
        Some((*delays.get(delays.len() / 2)?, *delays.get(delays.len() * 19 / 20)?))
    }
}

impl Drop for Pace {
    fn drop(&mut self) {
        if let Some((usual, slow)) = self.summary() {
            tracing::debug!(?usual, ?slow, "réponse du serveur à une touche");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_la_premiere_reponse_compte() {
        let pace = Pace::default();
        pace.answered();
        assert!(pace.summary().is_none());
        pace.asked();
        std::thread::sleep(Duration::from_millis(5));
        pace.asked();
        pace.answered();
        pace.answered();
        assert!(pace.summary().is_some_and(|(usual, _)| usual >= Duration::from_millis(5)));
        for _ in 0..KEPT + 10 {
            pace.asked();
            pace.answered();
        }
        assert_eq!(pace.0.lock().unwrap().delays.len(), KEPT);
    }
}
