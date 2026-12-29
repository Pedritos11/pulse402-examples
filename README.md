# Pulse402 examples

Command line examples for [Pulse402](https://pulse402.com), a crypto data API covering Polymarket and Kalshi prediction markets and Solana pump.fun activity. The Python scripts only read data and print it. The Rust example shows a local pre-buy lookup for `sol-trade-sdk`.

## Contents

- `spread_scan.py`: lists matched Polymarket and Kalshi markets with the price on each venue, sorted by price gap.
- `pump_check.py`: shows the current pump.fun market regime and gatekeeper results for token mint addresses.
- `sol_trade_sdk_risk_gate/`: Rust example that refreshes Pulse402 pump.fun gatekeeper and deployer data in the background and implements the `sol-trade-sdk` `TradeRiskGate` as a local cache lookup. See [sol_trade_sdk_risk_gate/README.md](sol_trade_sdk_risk_gate/README.md).

## Requirements

Python 3.9 or newer for the scripts. No third-party Python packages.

The Rust example needs Rust 1.85 or newer. See `sol_trade_sdk_risk_gate/README.md`.

## Get a free API key

Request a key with your email address, either through the form at https://pulse402.com or with:

```bash
curl -X POST https://api.pulse402.com/v1/free-key \
  -H "Content-Type: application/json" \
  -d '{"email": "you@example.com"}'
```

The key is sent by email. It is not included in the HTTP response.

## Setup

```bash
export PULSE402_API_KEY=your_key_here
```

The scripts read the key from this environment variable only. They do not load `.env` files; `.env.example` shows the variable name.

## Usage

### spread_scan.py

```bash
python3 spread_scan.py
python3 spread_scan.py --min-spread 200 --limit 10
python3 spread_scan.py --category Elections --min-confidence 0.9 --sort net
python3 spread_scan.py --json
```

| Flag | Default | Description |
| --- | --- | --- |
| `--min-spread BPS` | 0 | Keep pairs with `gross_spread_bps` at or above this value. It is the absolute mid-to-mid gap in basis points; 100 bps is 1 cent. |
| `--limit N` | 20 | Rows to print. |
| `--category TEXT` | none | Category filter, applied by the API. |
| `--min-confidence X` | API default 0.65 | Minimum match confidence, applied by the API. |
| `--sort {gap,net}` | gap | `gap` sorts by `gross_spread_bps`, `net` by `net_executable_spread_bps`, largest first. |
| `--json` | off | Print the filtered pairs as JSON. |
| `--base-url URL` | https://api.pulse402.com | API base URL. Your key is sent to this host. |
| `--timeout SECONDS` | 20 | Request timeout. |

Each run makes one API call and requests up to 100 pairs. If more pairs match on the server, the script says so on stderr.

### pump_check.py

```bash
python3 pump_check.py
python3 pump_check.py <MINT> [<MINT> ...]
python3 pump_check.py <MINT> --no-regime
python3 pump_check.py <MINT> --json
```

| Flag | Default | Description |
| --- | --- | --- |
| `--no-regime` | off | With mint addresses, skip the regime request. |
| `--json` | off | Print the raw JSON responses: one object without mints, a list with mints. |
| `--base-url URL` | https://api.pulse402.com | API base URL. Your key is sent to this host. |
| `--timeout SECONDS` | 20 | Request timeout. |

The regime is one API call and each mint is one more. The gatekeeper covers recent launches and recently graduated tokens; other mints are reported as not found.

## Example output

`spread_scan.py`:

With a valid key, `python3 spread_scan.py --limit 5` prints a table like this. This output comes from the same server code run locally on a saved copy of the prediction-market data from 2026-12-26, so live values will differ:

```text
$ python3 spread_scan.py --limit 5
Pairs shown: 5 | returned: 33 | total_matching: 33
Collector last_run_at: 2026-12-26T15:18:55Z | stale: true

#  Market                                            Category   Poly YES bid/ask  Kalshi YES bid/ask  Gap bps  Net exec bps  Direction             Conf  Min top liq $  Poly fee/contract  Kalshi fee/contract
-  ------------------------------------------------  ---------  ----------------  ------------------  -------  ------------  --------------------  ----  -------------  -----------------  -------------------
1  Will Gavin Newsom win the 2028 US Presidentia...  Elections  0.063/0.064       0.084/0.085         210      70.05         BUY_POLY_SELL_KALSHI  0.98  227.15         0.002995           0.01
2  Will Jean-Luc Mélenchon win the 2027 French p...  Elections  0.1/0.11          0.089/0.09          155      -45           BUY_KALSHI_SELL_POLY  0.98  204.24         0.0045             0.01
3  Will David Lisnard win the 2027 French presid...  Elections  0.293/0.294       0.3/0.31            115      -243.78       BUY_POLY_SELL_KALSHI  0.98  3664.32        0.010378           0.02
4  Will Fulham FC win on 2026-12-26?                 Sports     0.04/0.05         0.05/0.06           100      -123.75       BUY_POLY_SELL_KALSHI  0.87  271.17         0.002375           0.01
5  Will Celtic FC win on 2026-12-26?                 Sports     0.81/0.82         0.8/0.81            100      -276.95       BUY_KALSHI_SELL_POLY  0.97  47.3           0.007695           0.02

Fee model:
units: Prices are probabilities in USD per $1 payout contract. Spreads are in basis points of the $1
    payout (1 cent = 100 bps).
polymarket_taker_fee: fee_per_share = feeRate * (P * (1 - P)) ^ exponent, using the market's
    published Gamma feeSchedule (rate, exponent). Makers pay no fee. If no feeSchedule is published
    and fees are not disabled, rate 0.05 (highest published taker rate) is assumed. Taker rebates
    are ignored.
kalshi_taker_fee: fee_per_contract = ceil(0.07 * fee_multiplier * P * (1 - P) * 100) / 100 USD, i.e.
    rounded up to the next cent per contract (conservative). fee_multiplier comes from the Kalshi
    series (default 1). P*(1-P) is symmetric, so the fee is the same for YES at P or NO at 1-P.
gross_spread_bps: Absolute mid-to-mid difference |polymarket_yes_mid - kalshi_yes_mid| * 10000.
net_executable_spread_bps: gross_executable_spread_bps minus taker fees on both legs (buy YES on one
    venue at its ask, sell YES on the other at its bid, equivalently buy NO there) * 10000.
caveat: Resolution rules, settlement sources and timing can differ between venues even for matched
    titles. Spreads are informational and ignore slippage beyond top of book, capital lock-up and
    withdrawal costs.

Informational cross-venue prediction market data, not financial advice.
```

Without a key, against the live API:

```text
$ python3 spread_scan.py
HTTP 402: this request needs an API key or an x402 payment.
A free key (from https://pulse402.com or POST /v1/free-key) includes 1,000
prediction-market calls per month at 10 requests/min, separate from the
10,000 pump.fun calls per month. When the free pool is used up, the API
falls back to x402 pay-per-call (HTTP 402).
Set the PULSE402_API_KEY environment variable to use a key.
No PULSE402_API_KEY was set, so no key was sent.
$ echo $?
2
```

`pump_check.py`:

Without a key, against the live API:

```text
$ python3 pump_check.py
HTTP 402: this request needs an API key or an x402 payment.
A free key (from https://pulse402.com or POST /v1/free-key) includes 10,000
pump.fun calls per month at 30 requests/min, separate from the 1,000
prediction-market calls per month. When the free pool is used up, the API
falls back to x402 pay-per-call (HTTP 402).
Set the PULSE402_API_KEY environment variable to use a key.
No PULSE402_API_KEY was set, so no key was sent.
$ echo $?
2
```

With a valid key, the script prints the regime fields `regime_status`, `explanation`, `observed_at`, `pump_creates_1h`, `pump_grads_1h`, `grad_rate_1h`, `share_alive_30m`, `grads_1h_p25_14d`, `grads_1h_p75_14d`, `median_grad_ath_x_last20`, `sol_usd` and `cache_built_at`. With mint addresses it also prints each token's `verdict`, `risk_score`, `data_status`, `verdict_basis`, `reasons` and coverage notes. Fields the API returns as `null` are printed as `-`.

## Free tier and quota

| Pool | Calls per month | Rate limit | Endpoints |
| --- | --- | --- | --- |
| pump.fun | 10,000 | 30 req/min | 4 |
| Prediction markets | 1,000 | 10 req/min | 6 |

The two pools are separate. Months are UTC calendar months.

## x402 fallback

When a pool is used up, its rate limit is reached, or no key is given, the API answers HTTP 402 with x402 payment requirements for USDC on Base (`eip155:8453`). These scripts do not pay. They print a message and exit with code 2.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. For `pump_check.py` this includes mints that were not found. |
| 2 | HTTP 402, payment or API key required. Also used for invalid command line arguments. |
| 3 | HTTP 401, invalid or revoked API key, or a malformed key value. |
| 4 | HTTP 429, rate limited. |
| 5 | Other API error or invalid response. For `pump_check.py` this includes an invalid mint address; the remaining mints are still checked. |
| 6 | Network error or timeout. |

## Pro

Pro costs $49/month at https://pulse402.com and has no monthly call cap.

## MCP server

- npm package `pulse402-mcp`: https://www.npmjs.com/package/pulse402-mcp
- Source: https://github.com/Pedritos11/pulse402-mcp
- Remote MCP: https://api.pulse402.com/mcp

## Dataset

A pump.fun sample dataset: https://huggingface.co/datasets/Pedritos11/pulse402-pumpfun-sample

## API reference

- Documentation: https://pulse402.com/docs/
- OpenAPI: https://api.pulse402.com/openapi.json
- llms.txt: https://pulse402.com/llms.txt

## Note on spreads

Spreads are informational. Resolution rules, settlement sources and timing can differ between venues, even for markets with matching titles. Nothing here is financial advice.

## License

MIT. See [LICENSE](LICENSE).
