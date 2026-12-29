//! Cheap-read local cache. Readers load an immutable snapshot; writers publish
//! a replacement. The buy path never takes a lock and never does I/O.

use crate::policy::PlaceholderPolicy;
use crate::types::MintRecord;
use arc_swap::ArcSwap;
use solana_sdk::pubkey::Pubkey;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub type RiskSnapshot = HashMap<Pubkey, MintRecord>;

/// Shared watch list plus the published snapshot the gate reads.
#[derive(Clone)]
pub struct RiskCache {
    snapshot: Arc<ArcSwap<RiskSnapshot>>,
    watched_mints: Arc<Mutex<HashSet<Pubkey>>>,
    watched_deployers: Arc<Mutex<HashSet<Pubkey>>>,
}

impl Default for RiskCache {
    fn default() -> Self {
        Self::new()
    }
}

impl RiskCache {
    pub fn new() -> Self {
        Self {
            snapshot: Arc::new(ArcSwap::from_pointee(RiskSnapshot::new())),
            watched_mints: Arc::new(Mutex::new(HashSet::new())),
            watched_deployers: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn snapshot_handle(&self) -> Arc<ArcSwap<RiskSnapshot>> {
        self.snapshot.clone()
    }

    /// Local lookup used by the risk gate. No I/O.
    #[inline]
    pub fn get(&self, mint: &Pubkey) -> Option<MintRecord> {
        self.snapshot.load().get(mint).cloned()
    }

    /// Same lookup without cloning the record. Used on the hot path.
    #[inline]
    pub fn with_record<R>(&self, mint: &Pubkey, f: impl FnOnce(Option<&MintRecord>) -> R) -> R {
        let guard = self.snapshot.load();
        f(guard.get(mint))
    }

    pub fn publish(&self, next: RiskSnapshot) {
        self.snapshot.store(Arc::new(next));
    }

    pub fn watch_mint(&self, mint: Pubkey) {
        if let Ok(mut set) = self.watched_mints.lock() {
            set.insert(mint);
        } else {
            tracing::error!("watched mint lock poisoned");
        }
    }

    pub fn watch_deployer(&self, wallet: Pubkey) {
        if let Ok(mut set) = self.watched_deployers.lock() {
            set.insert(wallet);
        } else {
            tracing::error!("watched deployer lock poisoned");
        }
    }

    pub fn watched_mints(&self) -> Vec<Pubkey> {
        self.watched_mints
            .lock()
            .map(|s| s.iter().copied().collect())
            .unwrap_or_else(|_| {
                tracing::error!("watched mint lock poisoned");
                Vec::new()
            })
    }

    pub fn watched_deployers(&self) -> Vec<Pubkey> {
        self.watched_deployers
            .lock()
            .map(|s| s.iter().copied().collect())
            .unwrap_or_else(|_| {
                tracing::error!("watched deployer lock poisoned");
                Vec::new()
            })
    }

    pub fn current_len(&self) -> usize {
        self.snapshot.load().len()
    }

    pub fn is_fresh(&self, mint: &Pubkey, policy: &PlaceholderPolicy, now: Instant) -> bool {
        self.with_record(mint, |record| {
            record.is_some_and(|r| policy.is_fresh(r, now))
        })
    }
}
