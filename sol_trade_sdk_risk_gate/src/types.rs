//! Parsed Pulse402 fields. Missing or unmeasured values stay `None`.

use serde::Deserialize;
use solana_sdk::pubkey::Pubkey;
use std::time::Instant;

/// Coverage metadata returned by gatekeeper and deployer endpoints.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Coverage {
    pub measured: Option<bool>,
    pub data_status: Option<String>,
    pub notes: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LaunchInfo {
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub creator: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DeployerRef {
    pub wallet: Option<String>,
}

/// `GET /v1/gatekeeper/{mint}` body. Numeric fields are `Option` so a JSON
/// `null` is not turned into `0`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct GatekeeperResponse {
    pub mint: Option<String>,
    pub verdict: Option<String>,
    pub risk_score: Option<f64>,
    pub data_status: Option<String>,
    pub verdict_basis: Option<String>,
    pub reasons: Option<Vec<String>>,
    pub creator: Option<String>,
    pub deployer_wallet: Option<String>,
    pub deployer: Option<DeployerRef>,
    pub launch: Option<LaunchInfo>,
    pub coverage: Option<Coverage>,
}

impl GatekeeperResponse {
    pub fn creator_wallet(&self) -> Option<&str> {
        self.deployer
            .as_ref()
            .and_then(|d| d.wallet.as_deref())
            .or(self.deployer_wallet.as_deref())
            .or(self.creator.as_deref())
            .or_else(|| self.launch.as_ref().and_then(|l| l.creator.as_deref()))
            .filter(|s| !s.is_empty())
    }
}

/// `GET /v1/deployer/{wallet}` body.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DeployerResponse {
    pub wallet: Option<String>,
    pub total_launches: Option<u64>,
    pub graduations: Option<u64>,
    pub graduation_rate: Option<f64>,
    pub serial_launcher: Option<bool>,
    pub risk_label: Option<String>,
    pub coverage: Option<Coverage>,
}

/// Cached gatekeeper view for one mint.
#[derive(Clone, Debug)]
pub struct GatekeeperSnapshot {
    pub mint: String,
    pub verdict: Option<String>,
    pub risk_score: Option<f64>,
    pub data_status: Option<String>,
    pub verdict_basis: Option<String>,
    pub reasons: Vec<String>,
    pub creator: Option<String>,
    pub coverage_measured: Option<bool>,
    pub http_status: u16,
    pub not_found: bool,
}

impl GatekeeperSnapshot {
    pub fn from_response(http_status: u16, body: GatekeeperResponse, not_found: bool) -> Self {
        let creator = body.creator_wallet().map(str::to_string);
        Self {
            mint: body.mint.unwrap_or_default(),
            verdict: body.verdict,
            risk_score: body.risk_score,
            data_status: body.data_status,
            verdict_basis: body.verdict_basis,
            reasons: body.reasons.unwrap_or_default(),
            creator,
            coverage_measured: body.coverage.and_then(|c| c.measured),
            http_status,
            not_found,
        }
    }
}

/// Cached deployer view.
#[derive(Clone, Debug)]
pub struct DeployerSnapshot {
    pub wallet: String,
    pub total_launches: Option<u64>,
    pub graduations: Option<u64>,
    pub graduation_rate: Option<f64>,
    pub serial_launcher: Option<bool>,
    pub risk_label: Option<String>,
    pub coverage_measured: Option<bool>,
}

impl DeployerSnapshot {
    pub fn from_response(wallet: String, body: DeployerResponse) -> Self {
        Self {
            wallet: body.wallet.unwrap_or(wallet),
            total_launches: body.total_launches,
            graduations: body.graduations,
            graduation_rate: body.graduation_rate,
            serial_launcher: body.serial_launcher,
            risk_label: body.risk_label,
            coverage_measured: body.coverage.and_then(|c| c.measured),
        }
    }
}

/// One mint entry in the published snapshot.
#[derive(Clone, Debug)]
pub struct MintRecord {
    pub mint: Pubkey,
    pub fetched_at: Instant,
    pub gatekeeper: GatekeeperSnapshot,
    pub deployer: Option<DeployerSnapshot>,
}
