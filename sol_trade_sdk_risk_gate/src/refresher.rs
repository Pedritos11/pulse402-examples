//! Background refresher. All Pulse402 HTTP stays here.

use crate::cache::{RiskCache, RiskSnapshot};
use crate::client::Pulse402Client;
use crate::rate_limit::FreeTierLimiter;
use crate::types::{DeployerSnapshot, GatekeeperSnapshot, MintRecord};
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

pub struct Refresher {
    client: Pulse402Client,
    cache: RiskCache,
    limiter: Arc<FreeTierLimiter>,
    interval: Duration,
}

impl Refresher {
    pub fn new(
        client: Pulse402Client,
        cache: RiskCache,
        limiter: Arc<FreeTierLimiter>,
        interval: Duration,
    ) -> Self {
        Self {
            client,
            cache,
            limiter,
            interval,
        }
    }

    /// Refresh once. Errors are logged; this method does not panic.
    pub async fn refresh_once(&self) {
        let mut next: RiskSnapshot = (*self.cache.snapshot_handle().load_full()).clone();
        let mints = self.cache.watched_mints();
        for mint in mints {
            if !self.limiter.acquire().await {
                break;
            }
            match self.fetch_mint(mint).await {
                Ok(record) => {
                    if let Some(creator) = record.gatekeeper.creator.as_deref() {
                        if let Ok(wallet) = Pubkey::from_str(creator) {
                            self.cache.watch_deployer(wallet);
                        }
                    }
                    next.insert(mint, record);
                }
                Err(err) => {
                    tracing::error!(mint = %mint, error = %err, "gatekeeper refresh failed");
                }
            }
        }

        let deployers = self.cache.watched_deployers();
        for wallet in deployers {
            if !self.limiter.acquire().await {
                break;
            }
            if let Err(err) = self.client.deployer(&wallet.to_string()).await {
                tracing::error!(wallet = %wallet, error = %err, "deployer refresh failed");
            }
        }

        self.cache.publish(next);
    }

    async fn fetch_mint(&self, mint: Pubkey) -> anyhow::Result<MintRecord> {
        let fetched = self.client.gatekeeper(&mint.to_string()).await?;
        let mut gatekeeper =
            GatekeeperSnapshot::from_response(fetched.status, fetched.body, fetched.not_found);
        if gatekeeper.mint.is_empty() {
            gatekeeper.mint = mint.to_string();
        }

        let mut deployer = None;
        if let Some(wallet) = gatekeeper.creator.clone() {
            if !self.limiter.acquire().await {
                tracing::error!(mint = %mint, "rate limit reached before deployer fetch");
            } else {
                match self.client.deployer(&wallet).await {
                    Ok(body) => deployer = Some(DeployerSnapshot::from_response(wallet, body)),
                    Err(err) => {
                        tracing::error!(
                            mint = %mint,
                            wallet = %wallet,
                            error = %err,
                            "deployer refresh failed"
                        );
                    }
                }
            }
        }

        Ok(MintRecord {
            mint,
            fetched_at: Instant::now(),
            gatekeeper,
            deployer,
        })
    }

    /// Run until `shutdown` is true. Fetch errors stay in the logs.
    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        loop {
            self.refresh_once().await;
            tokio::select! {
                _ = tokio::time::sleep(self.interval) => {}
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    }
}
