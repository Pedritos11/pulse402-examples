//! Pulse402 pump.fun data behind the sol-trade-sdk pre-buy risk gate.
//!
//! `sol_trade_sdk::TradeRiskGate::check_buy` runs inline on the buy path and
//! must stay a local lookup. This crate fetches Pulse402 in a background
//! refresher, publishes an immutable snapshot, and implements the SDK trait
//! against that snapshot.

pub mod cache;
pub mod client;
pub mod gate;
pub mod policy;
pub mod rate_limit;
pub mod refresher;
pub mod types;

pub use cache::RiskCache;
pub use client::Pulse402Client;
pub use gate::Pulse402RiskGate;
pub use policy::{MissAction, PlaceholderPolicy};
pub use rate_limit::FreeTierLimiter;
pub use refresher::Refresher;
pub use types::{DeployerSnapshot, GatekeeperSnapshot, MintRecord};
