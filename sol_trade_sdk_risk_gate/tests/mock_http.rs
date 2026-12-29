//! Mocked Pulse402 HTTP. The gate lookup must not call this server.

use sol_trade_sdk::trading::core::params::{DexParamEnum, PumpFunParams};
use sol_trade_sdk::trading::factory::DexType;
use sol_trade_sdk::{TradeBuyParams, TradeRiskGate, TradeTokenType};
use sol_trade_sdk_risk_gate::{
    FreeTierLimiter, MissAction, PlaceholderPolicy, Pulse402Client, Pulse402RiskGate, Refresher,
    RiskCache,
};
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const MINT_PASS: &str = "B5VX5cMKi7vbgwmdekg6XSFzDgsbm7bFheEyshCDpump";
const MINT_UNKNOWN: &str = "4rK1GZyT5euP2BE64cBKE3Ae3CEnSkYj39EVjrwDpump";
const CREATOR: &str = "w6fe4EP7MeX9NECw1nnMyam7hjfoiWrUcvMxUf7awMx";

struct MockState {
    requests: AtomicUsize,
    last_key: Mutex<Option<String>>,
}

async fn spawn_mock() -> (String, Arc<MockState>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock server");
    let addr = listener.local_addr().expect("mock addr");
    let state = Arc::new(MockState {
        requests: AtomicUsize::new(0),
        last_key: Mutex::new(None),
    });
    let state_clone = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let state = state_clone.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = match socket.read(&mut buf).await {
                    Ok(n) => n,
                    Err(_) => return,
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                state.requests.fetch_add(1, Ordering::SeqCst);
                if let Some(line) = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("x-api-key:"))
                {
                    if let Ok(mut slot) = state.last_key.lock() {
                        *slot = Some(
                            line.split_once(':')
                                .map(|(_, v)| v.trim().to_string())
                                .unwrap_or_default(),
                        );
                    }
                }
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = route(path);
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}"), state)
}

fn route(path: &str) -> (&'static str, String) {
    if path == format!("/v1/gatekeeper/{MINT_PASS}") {
        (
            "200 OK",
            serde_json::json!({
                "mint": MINT_PASS,
                "verdict": "PASS",
                "risk_score": 12.0,
                "data_status": "OK",
                "verdict_basis": "RULES",
                "reasons": [],
                "creator": CREATOR,
                "coverage": { "measured": true, "data_status": "OK" }
            })
            .to_string(),
        )
    } else if path == format!("/v1/gatekeeper/{MINT_UNKNOWN}") {
        (
            "200 OK",
            serde_json::json!({
                "mint": MINT_UNKNOWN,
                "verdict": "INSUFFICIENT_DATA",
                "risk_score": null,
                "data_status": "INSUFFICIENT_DATA",
                "verdict_basis": "INSUFFICIENT_DATA",
                "snipers_bundles": { "snipers_available": false, "early_buyers": null, "bundle_wallets": null },
                "coverage": { "measured": false, "data_status": "INSUFFICIENT_DATA" }
            })
            .to_string(),
        )
    } else if path.starts_with("/v1/gatekeeper/") {
        (
            "404 Not Found",
            serde_json::json!({
                "error": "mint_not_found",
                "message": "mint is outside the live gatekeeper window",
                "coverage": { "measured": false }
            })
            .to_string(),
        )
    } else if path == format!("/v1/deployer/{CREATOR}") {
        (
            "200 OK",
            serde_json::json!({
                "wallet": CREATOR,
                "total_launches": 4,
                "graduations": null,
                "graduation_rate": null,
                "serial_launcher": false,
                "risk_label": "LOW_HISTORY",
                "coverage": { "measured": true }
            })
            .to_string(),
        )
    } else {
        ("404 Not Found", "{\"error\":\"not_found\"}".to_string())
    }
}

fn buy_params(mint: Pubkey) -> TradeBuyParams {
    TradeBuyParams {
        dex_type: DexType::PumpFun,
        input_token_type: TradeTokenType::SOL,
        mint,
        input_token_amount: 1,
        slippage_basis_points: Some(100),
        recent_blockhash: None,
        extension_params: DexParamEnum::PumpFun(PumpFunParams::immediate_sell(
            Pubkey::default(),
            Pubkey::default(),
            false,
        )),
        address_lookup_table_accounts: Vec::new(),
        wait_tx_confirmed: false,
        wait_for_all_submits: false,
        create_input_token_ata: false,
        close_input_token_ata: false,
        create_mint_ata: false,
        durable_nonce: None,
        fixed_output_token_amount: None,
        gas_fee_strategy: sol_trade_sdk::common::GasFeeStrategy::new(),
        simulate: true,
        use_exact_sol_amount: Some(true),
        grpc_recv_us: None,
    }
}

#[tokio::test]
async fn refresher_populates_cache_and_gate_does_no_http() {
    let (base, state) = spawn_mock().await;
    let cache = RiskCache::new();
    let mint = Pubkey::from_str(MINT_PASS).unwrap();
    cache.watch_mint(mint);

    let client = Pulse402Client::new(base, Some("p402_test_free".into())).unwrap();
    let refresher = Refresher::new(
        client,
        cache.clone(),
        Arc::new(FreeTierLimiter::new(30, 10_000)),
        Duration::from_secs(30),
    );
    refresher.refresh_once().await;

    let after_refresh = state.requests.load(Ordering::SeqCst);
    assert!(after_refresh >= 2, "expected gatekeeper + deployer fetches");
    assert_eq!(
        state.last_key.lock().unwrap().as_deref(),
        Some("p402_test_free")
    );

    let record = cache.get(&mint).expect("cached mint");
    assert_eq!(record.gatekeeper.verdict.as_deref(), Some("PASS"));
    assert_eq!(record.gatekeeper.risk_score, Some(12.0));
    assert_eq!(
        record.deployer.as_ref().and_then(|d| d.graduation_rate),
        None,
        "null graduation_rate must stay unknown"
    );
    assert_eq!(
        record.deployer.as_ref().and_then(|d| d.graduations),
        None,
        "null graduations must stay unknown, not 0"
    );

    let gate = Pulse402RiskGate::new(cache, PlaceholderPolicy::default());
    let params = buy_params(mint);
    gate.check_buy(&params)
        .expect("PASS mint should pass placeholder policy");

    let start = Instant::now();
    for _ in 0..50_000 {
        gate.check_buy(&params).expect("cached PASS");
    }
    let elapsed = start.elapsed();
    assert_eq!(
        state.requests.load(Ordering::SeqCst),
        after_refresh,
        "check_buy must not perform HTTP"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "50k local lookups took {elapsed:?}"
    );
}

#[tokio::test]
async fn insufficient_data_is_not_treated_as_pass() {
    let (base, _) = spawn_mock().await;
    let cache = RiskCache::new();
    let mint = Pubkey::from_str(MINT_UNKNOWN).unwrap();
    cache.watch_mint(mint);
    let client = Pulse402Client::new(base, Some("p402_test_free".into())).unwrap();
    let refresher = Refresher::new(
        client,
        cache.clone(),
        Arc::new(FreeTierLimiter::new(30, 10_000)),
        Duration::from_secs(30),
    );
    refresher.refresh_once().await;

    let record = cache.get(&mint).expect("cached mint");
    assert_eq!(
        record.gatekeeper.verdict.as_deref(),
        Some("INSUFFICIENT_DATA")
    );
    assert_eq!(record.gatekeeper.risk_score, None);

    let gate = Pulse402RiskGate::new(cache, PlaceholderPolicy::default());
    let err = gate.check_buy(&buy_params(mint)).unwrap_err().to_string();
    assert!(err.contains("INSUFFICIENT_DATA"), "{err}");
}

#[tokio::test]
async fn cache_miss_follows_configured_default_without_http() {
    let (base, state) = spawn_mock().await;
    let cache = RiskCache::new();
    let mint = Pubkey::new_unique();

    let mut skip_policy = PlaceholderPolicy::default();
    skip_policy.on_miss = MissAction::Skip;
    let skip_gate = Pulse402RiskGate::new(cache.clone(), skip_policy);
    assert!(skip_gate.check_buy(&buy_params(mint)).is_err());

    let mut allow_policy = PlaceholderPolicy::default();
    allow_policy.on_miss = MissAction::Allow;
    let allow_gate = Pulse402RiskGate::new(cache, allow_policy);
    allow_gate
        .check_buy(&buy_params(mint))
        .expect("miss allow must not block");

    assert_eq!(state.requests.load(Ordering::SeqCst), 0);
    let _ = base;
}

#[test]
fn parse_null_numeric_fields_as_unknown() {
    let body: sol_trade_sdk_risk_gate::types::GatekeeperResponse =
        serde_json::from_value(serde_json::json!({
            "mint": MINT_UNKNOWN,
            "verdict": "INSUFFICIENT_DATA",
            "risk_score": null
        }))
        .unwrap();
    assert_eq!(body.risk_score, None);

    let deployer: sol_trade_sdk_risk_gate::types::DeployerResponse =
        serde_json::from_value(serde_json::json!({
            "wallet": CREATOR,
            "total_launches": null,
            "graduation_rate": null
        }))
        .unwrap();
    assert_eq!(deployer.total_launches, None);
    assert_eq!(deployer.graduation_rate, None);
}
