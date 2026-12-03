//! Per-pool request pacing for rate-limited upstreams.
//!
//! doi.org content negotiation redirects to `api.crossref.org/.../transform`,
//! so DOI and Crossref lookups share Crossref's limits (public pool: 5 req/s,
//! one concurrent request). Callers hold a [`PoolSlot`] for a whole
//! request-with-retries, so a rate-limit backoff also holds back the others.

use super::Upstream;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::Instant;

const CROSSREF_CONCURRENCY: usize = 1;
const CROSSREF_MIN_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) struct PoolGate {
    permits: Semaphore,
    next_slot: Mutex<Option<Instant>>,
    interval: Duration,
}

pub(crate) struct PoolSlot<'a> {
    gate: &'a PoolGate,
    _permit: SemaphorePermit<'a>,
}

impl PoolGate {
    pub(crate) fn new(concurrency: usize, interval: Duration) -> Self {
        Self {
            permits: Semaphore::new(concurrency.max(1)),
            next_slot: Mutex::new(None),
            interval,
        }
    }

    pub(crate) async fn acquire(&self) -> PoolSlot<'_> {
        // INVARIANT: the semaphore is never closed.
        let permit = self.permits.acquire().await.expect("pool gate is open");
        PoolSlot {
            gate: self,
            _permit: permit,
        }
    }

    /// Reserves the next send slot and returns how long to wait for it.
    fn reserve(&self, now: Instant) -> Duration {
        let mut next = self.next_slot.lock().unwrap_or_else(|e| e.into_inner());
        let start = next.map_or(now, |slot| slot.max(now));
        *next = Some(start + self.interval);
        start - now
    }
}

impl PoolSlot<'_> {
    /// Waits until the pool's minimum interval since its last send has elapsed.
    pub(crate) async fn pace(&self) {
        let wait = self.gate.reserve(Instant::now());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

static CROSSREF_GATE: LazyLock<PoolGate> =
    LazyLock::new(|| PoolGate::new(CROSSREF_CONCURRENCY, CROSSREF_MIN_INTERVAL));

fn gate_for(upstream: Upstream) -> Option<&'static PoolGate> {
    match upstream {
        Upstream::Doi | Upstream::Crossref => Some(&CROSSREF_GATE),
        _ => None,
    }
}

/// Acquires the rate pool of `upstream`, if it has one.
pub(crate) async fn acquire(upstream: Option<Upstream>) -> Option<PoolSlot<'static>> {
    match upstream.and_then(gate_for) {
        Some(gate) => Some(gate.acquire().await),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_doi_and_crossref_share_one_gate() {
        let doi = gate_for(Upstream::Doi).unwrap();
        let crossref = gate_for(Upstream::Crossref).unwrap();
        assert!(std::ptr::eq(doi, crossref));
        assert!(gate_for(Upstream::Dblp).is_none());
    }

    #[test]
    fn test_reserve_spaces_consecutive_sends() {
        let gate = PoolGate::new(1, Duration::from_millis(100));
        let t0 = Instant::now();
        assert_eq!(gate.reserve(t0), Duration::ZERO);
        assert_eq!(gate.reserve(t0), Duration::from_millis(100));
        assert_eq!(gate.reserve(t0), Duration::from_millis(200));
        let later = t0 + Duration::from_secs(5);
        assert_eq!(gate.reserve(later), Duration::ZERO);
    }

    #[tokio::test]
    async fn test_gate_serializes_holders() {
        let gate = PoolGate::new(1, Duration::ZERO);
        let first = gate.acquire().await;
        assert!(gate.permits.try_acquire().is_err());
        drop(first);
        assert!(gate.permits.try_acquire().is_ok());
    }
}
