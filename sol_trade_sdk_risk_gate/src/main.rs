//! Demo: refresh Pulse402 in the background, then run the local risk gate.
//! This binary does not submit trades.

use anyhow::{anyhow, Context};
use sol_trade_sdk::trading::core::params::{DexParamEnum, PumpFunParams};
use sol_trade_sdk::trading::factory::DexType;
use sol_trade_sdk::{TradeBuyParams, TradeRiskGate, TradeTokenType};
use sol_trade_sdk_risk_gate::{
    FreeTierLimiter, MissAction, PlaceholderPolicy, Pulse402Client, Pulse402RiskGate, Refresher,
    RiskCache,
};
use solana_sdk::pubkey::Pubkey;
use std::env;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

fn usage() {
    eprintln!(
        "Usage: sol_trade_sdk_risk_gate --mint <MINT> [--mint <MINT> ...] [options]

Options:
  --mint <MINT>           pump.fun mint to watch (repeatable)
  --deployer <WALLET>     extra deployer wallet to refresh
  --on-miss allow|skip    cache miss policy (default skip)
  --refresh-secs <N>      refresher interval (default 30)
  --base-url <URL>        API base URL (default https://api.pulse402.com)
  --once                  refresh once, print gate results, run the lookup bench
  --bench-only            skip HTTP; seed nothing and time cache misses
"
    );
}

struct Args {
    mints: Vec<Pubkey>,
    deployers: Vec<Pubkey>,
    on_miss: MissAction,
    refresh_secs: u64,
    base_url: String,
    once: bool,
    bench_only: bool,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut args = Args {
        mints: Vec::new(),
        deployers: Vec::new(),
        on_miss: MissAction::Skip,
        refresh_secs: 30,
        base_url: sol_trade_sdk_risk_gate::client::DEFAULT_BASE_URL.to_string(),
        once: false,
        bench_only: false,
    };
    let mut iter = env::args().skip(1);
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--mint" => {
                let value = iter.next().ok_or_else(|| anyhow!("--mint needs a value"))?;
                args.mints.push(parse_pubkey(&value)?);
            }
            "--deployer" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--deployer needs a value"))?;
                args.deployers.push(parse_pubkey(&value)?);
            }
            "--on-miss" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--on-miss needs allow or skip"))?;
                args.on_miss = match value.as_str() {
                    "allow" => MissAction::Allow,
                    "skip" => MissAction::Skip,
                    _ => return Err(anyhow!("--on-miss must be allow or skip")),
                };
            }
            "--refresh-secs" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow!("--refresh-secs needs a value"))?;
                args.refresh_secs = value
                    .parse()
                    .map_err(|_| anyhow!("--refresh-secs must be an integer"))?;
            }
            "--base-url" => {
                args.base_url = iter
                    .next()
                    .ok_or_else(|| anyhow!("--base-url needs a value"))?;
            }
            "--once" => args.once = true,
            "--bench-only" => args.bench_only = true,
            "-h" | "--help" => {
                usage();
                return Err(anyhow!("help"));
            }
            other => return Err(anyhow!("unknown argument {other}")),
        }
    }
    Ok(args)
}

fn parse_pubkey(value: &str) -> anyhow::Result<Pubkey> {
    Pubkey::from_str(value).map_err(|_| anyhow!("invalid address: {value}"))
}

fn dummy_buy_params(mint: Pubkey) -> TradeBuyParams {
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

fn run_lookup_bench(gate: &Pulse402RiskGate, mint: Pubkey, iterations: u32) {
    let params = dummy_buy_params(mint);
    let start = Instant::now();
    for _ in 0..iterations {
        let _ = gate.check_buy(&params);
    }
    let elapsed = start.elapsed();
    let per = elapsed.as_nanos() / u128::from(iterations.max(1));
    println!(
        "lookup bench: {iterations} check_buy calls in {elapsed:?} ({per} ns/call), no HTTP on this path"
    );
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            usage();
            return Err(err);
        }
    };
    let cache = RiskCache::new();
    let mut policy = PlaceholderPolicy::default();
    policy.on_miss = args.on_miss;
    let gate = Pulse402RiskGate::new(cache.clone(), policy);

    if args.bench_only {
        let mint = args
            .mints
            .first()
            .copied()
            .unwrap_or_else(Pubkey::new_unique);
        run_lookup_bench(&gate, mint, 100_000);
        return Ok(());
    }

    if args.mints.is_empty() {
        usage();
        return Err(anyhow!("at least one --mint is required"));
    }

    let api_key = env::var("PULSE402_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if api_key.is_none() {
        return Err(anyhow!(
            "Set PULSE402_API_KEY. Free key: https://pulse402.com or POST https://api.pulse402.com/v1/free-key"
        ));
    }

    for mint in &args.mints {
        cache.watch_mint(*mint);
    }
    for wallet in &args.deployers {
        cache.watch_deployer(*wallet);
    }

    let client = Pulse402Client::new(args.base_url, api_key)?;
    let limiter = Arc::new(FreeTierLimiter::free_tier());
    let refresher = Refresher::new(
        client,
        cache.clone(),
        limiter,
        Duration::from_secs(args.refresh_secs.max(1)),
    );

    refresher.refresh_once().await;
    for mint in &args.mints {
        let params = dummy_buy_params(*mint);
        match gate.check_buy(&params) {
            Ok(()) => println!("gate allow {mint}"),
            Err(err) => println!("gate skip {mint}: {err}"),
        }
        if let Some(record) = cache.get(mint) {
            println!(
                "  verdict={:?} risk_score={:?} data_status={:?} deployer_label={:?} graduation_rate={:?}",
                record.gatekeeper.verdict,
                record.gatekeeper.risk_score,
                record.gatekeeper.data_status,
                record.deployer.as_ref().and_then(|d| d.risk_label.as_deref()),
                record.deployer.as_ref().and_then(|d| d.graduation_rate),
            );
        } else {
            println!("  cache miss (no network on the gate path)");
        }
    }

    if let Some(mint) = args.mints.first().copied() {
        run_lookup_bench(&gate, mint, 100_000);
    }

    if args.once {
        return Ok(());
    }

    let (tx, rx) = watch::channel(false);
    let handle = tokio::spawn(refresher.run(rx));
    println!("refresher running; press Ctrl-C to stop");
    tokio::signal::ctrl_c()
        .await
        .context("failed to listen for Ctrl-C")?;
    let _ = tx.send(true);
    let _ = handle.await;
    Ok(())
}
