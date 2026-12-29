# sol-trade-sdk pre-buy risk gate with Pulse402

This example shows how to feed [Pulse402](https://pulse402.com) pump.fun data into the pre-buy risk gate in [0xfnzero/sol-trade-sdk](https://github.com/0xfnzero/sol-trade-sdk) **without a network call on the buy path**.

The SDK gate is a synchronous trait. From `src/client/mod.rs` and `docs/PRE_BUY_RISK_GATE.md`:

```rust
pub trait TradeRiskGate: Send + Sync {
    fn check_buy(&self, params: &TradeBuyParams) -> Result<(), anyhow::Error>;
}

pub fn with_risk_gate(self, risk_gate: Arc<dyn TradeRiskGate>) -> TradingClient;
```

`TradingClient::buy` runs `check_buy` after request validation and before it builds or submits a transaction. The SDK does not fetch risk data and does not keep a risk cache. The application owns the source and the refresh.

## Why the buy path stays local

A remote Pulse402 lookup on every buy would add HTTP latency to the trade hot path. The SDK docs ask for the opposite layout:

```text
Pulse402 API -> background refresher -> immutable local snapshot
                                              |
market event -> build buy params -> risk gate lookup -> build/sign/submit
```

This crate:

1. Watches mint addresses (and deployer wallets found on those mints).
2. Refreshes `GET /v1/gatekeeper/{mint}` and `GET /v1/deployer/{wallet}` on a timer, with `X-API-Key` from `PULSE402_API_KEY`.
3. Publishes an `ArcSwap` snapshot.
4. Implements `TradeRiskGate` so `check_buy` only reads `params.mint` and that snapshot.

A cache miss never waits for HTTP. `--on-miss skip` (default) rejects the buy. `--on-miss allow` continues. Stale rows are treated as misses.

Unmeasured Pulse402 fields stay `null`. `INSUFFICIENT_DATA` is unknown and is not treated as `PASS`. A JSON `null` `risk_score` or `graduation_rate` is not turned into `0`.

## Placeholder policy

The allow/skip rules in `src/policy.rs` are labeled **PLACEHOLDER POLICY VALUES**. They are not a trading strategy. Replace them with your own rules.

Default placeholders:

| Field | Default | Meaning |
| --- | --- | --- |
| `allow_only_pass` | true | Allow only when the cached gatekeeper verdict is `PASS`. |
| `skip_caution` | true | Skip `CAUTION`. |
| `skip_avoid` | true | Skip `AVOID`. |
| `skip_insufficient_data` | true | Skip `INSUFFICIENT_DATA`. |
| `skip_deployer_serial_low_grad` | true | Skip when deployer `risk_label` is `SERIAL_LOW_GRAD`. |
| `on_miss` | skip | Miss or stale row. |
| `max_age` | 120s | Freshness window. |

## Rate limit

The refresher uses the free-key pump.fun pool: 30 requests/minute and 10,000 requests/month. It waits when the per-minute budget is used up. The monthly counter is in-process only. The buy path does not call the limiter.

## Get a free API key

Request a key with your email address at https://pulse402.com or with:

```bash
curl -X POST https://api.pulse402.com/v1/free-key \
  -H "Content-Type: application/json" \
  -d '{"email": "you@example.com"}'
```

The key is sent by email. A free key includes 10,000 pump.fun calls per month at 30 requests/minute.

```bash
export PULSE402_API_KEY=your_key_here
```

## Requirements

Rust 1.85 or newer (`sol-trade-sdk` 12.0.1 depends on `solana-sdk` 4.0.1).

## Run

From this directory:

```bash
cargo test
cargo run -- --bench-only
cargo run -- --mint <MINT> --once
cargo run -- --mint <MINT> --on-miss allow --refresh-secs 30
```

`--bench-only` times `check_buy` with an empty cache and makes no HTTP calls.

Live Pulse402 calls need `PULSE402_API_KEY`. Tests use a local mock server and do not need a key.

Attach the gate in a trading application:

```rust
let client = client.with_risk_gate(std::sync::Arc::new(gate));
```

This example does not submit trades.

## Layout

| File | Role |
| --- | --- |
| `src/gate.rs` | `impl TradeRiskGate for Pulse402RiskGate` |
| `src/cache.rs` | `ArcSwap` snapshot |
| `src/refresher.rs` | Background Pulse402 fetches |
| `src/client.rs` | HTTP client used only by the refresher |
| `src/rate_limit.rs` | Free-tier limiter |
| `src/policy.rs` | Placeholder allow/skip rules |
| `tests/mock_http.rs` | Mocked HTTP, miss policy, lookup timing |

## Note

Informational data only. Nothing here is financial advice.
