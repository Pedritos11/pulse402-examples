//! Placeholder allow/skip rules. These are not a trading strategy.

use crate::types::MintRecord;
use std::time::{Duration, Instant};

/// What `check_buy` does when the mint is missing or the cached row is stale.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissAction {
    /// Continue the buy. Availability-first placeholder.
    Allow,
    /// Reject the buy. Safety-first placeholder.
    Skip,
}

/// PLACEHOLDER POLICY VALUES.
///
/// Replace every field with your own rules. The defaults below only show how
/// Pulse402 verdicts can be mapped onto the SDK gate. They are not advice.
#[derive(Clone, Debug)]
pub struct PlaceholderPolicy {
    /// PLACEHOLDER: allow a buy only when the cached gatekeeper verdict is `PASS`.
    pub allow_only_pass: bool,
    /// PLACEHOLDER: skip when the gatekeeper verdict is `CAUTION`.
    pub skip_caution: bool,
    /// PLACEHOLDER: skip when the gatekeeper verdict is `AVOID`.
    pub skip_avoid: bool,
    /// PLACEHOLDER: `INSUFFICIENT_DATA` is unknown, never `PASS`. Skip when true.
    pub skip_insufficient_data: bool,
    /// PLACEHOLDER: skip when the deployer `risk_label` is `SERIAL_LOW_GRAD`.
    pub skip_deployer_serial_low_grad: bool,
    /// PLACEHOLDER: cache miss or stale row. Never waits for a network fetch.
    pub on_miss: MissAction,
    /// PLACEHOLDER: maximum age of a cached row before it is treated as a miss.
    pub max_age: Duration,
}

impl Default for PlaceholderPolicy {
    fn default() -> Self {
        Self {
            allow_only_pass: true,
            skip_caution: true,
            skip_avoid: true,
            skip_insufficient_data: true,
            skip_deployer_serial_low_grad: true,
            on_miss: MissAction::Skip,
            max_age: Duration::from_secs(120),
        }
    }
}

impl PlaceholderPolicy {
    pub fn is_fresh(&self, record: &MintRecord, now: Instant) -> bool {
        now.saturating_duration_since(record.fetched_at) <= self.max_age
    }

    /// Decide from a cached row. `None` means the caller should apply `on_miss`.
    pub fn decide(&self, record: &MintRecord) -> Result<(), String> {
        if record.gatekeeper.not_found {
            return Err("gatekeeper mint_not_found; coverage is unknown".to_string());
        }

        if self.skip_deployer_serial_low_grad {
            if let Some(label) = record
                .deployer
                .as_ref()
                .and_then(|d| d.risk_label.as_deref())
            {
                if label.eq_ignore_ascii_case("SERIAL_LOW_GRAD") {
                    return Err("PLACEHOLDER: deployer risk_label is SERIAL_LOW_GRAD".to_string());
                }
            }
        }

        let verdict = record.gatekeeper.verdict.as_deref().unwrap_or("");
        if verdict.eq_ignore_ascii_case("INSUFFICIENT_DATA")
            || record
                .gatekeeper
                .data_status
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("INSUFFICIENT_DATA"))
        {
            if self.skip_insufficient_data {
                return Err(
                    "PLACEHOLDER: gatekeeper verdict is INSUFFICIENT_DATA (unknown, not PASS)"
                        .to_string(),
                );
            }
            return Ok(());
        }

        if self.skip_avoid && verdict.eq_ignore_ascii_case("AVOID") {
            return Err("PLACEHOLDER: gatekeeper verdict is AVOID".to_string());
        }
        if self.skip_caution && verdict.eq_ignore_ascii_case("CAUTION") {
            return Err("PLACEHOLDER: gatekeeper verdict is CAUTION".to_string());
        }
        if self.allow_only_pass && !verdict.eq_ignore_ascii_case("PASS") {
            return Err(format!(
                "PLACEHOLDER: gatekeeper verdict is {:?}, not PASS",
                record.gatekeeper.verdict
            ));
        }
        Ok(())
    }
}
