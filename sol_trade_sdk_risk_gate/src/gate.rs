//! Implementation of `sol_trade_sdk::TradeRiskGate`.
//!
//! `check_buy` reads `params.mint` and the local snapshot only.

use crate::cache::RiskCache;
use crate::policy::{MissAction, PlaceholderPolicy};
use sol_trade_sdk::{TradeBuyParams, TradeRiskGate};
use std::sync::Arc;
use std::time::Instant;

/// Synchronous local gate. Attach with `TradingClient::with_risk_gate`.
pub struct Pulse402RiskGate {
    cache: RiskCache,
    policy: PlaceholderPolicy,
}

impl Pulse402RiskGate {
    pub fn new(cache: RiskCache, policy: PlaceholderPolicy) -> Self {
        Self { cache, policy }
    }

    pub fn cache(&self) -> &RiskCache {
        &self.cache
    }

    pub fn policy(&self) -> &PlaceholderPolicy {
        &self.policy
    }
}

impl TradeRiskGate for Pulse402RiskGate {
    fn check_buy(&self, params: &TradeBuyParams) -> Result<(), anyhow::Error> {
        let now = Instant::now();
        self.cache.with_record(&params.mint, |record| match record {
            Some(record) if self.policy.is_fresh(record, now) => {
                self.policy.decide(record).map_err(|reason| {
                    anyhow::anyhow!("risk gate rejected mint {}: {reason}", params.mint)
                })
            }
            Some(_) | None => match self.policy.on_miss {
                MissAction::Allow => Ok(()),
                MissAction::Skip => {
                    anyhow::bail!("risk verdict missing or stale for mint {}", params.mint)
                }
            },
        })
    }
}

/// Convenience for `TradingClient::with_risk_gate(Arc::new(gate))`.
pub fn shared_gate(cache: RiskCache, policy: PlaceholderPolicy) -> Arc<Pulse402RiskGate> {
    Arc::new(Pulse402RiskGate::new(cache, policy))
}
