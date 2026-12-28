#!/usr/bin/env python3
"""Cross-venue Polymarket vs Kalshi spread scanner for the Pulse402 API.

Python 3.9+, standard library only. Set PULSE402_API_KEY to use an API key.
"""

import argparse
import json
import os
import sys
import textwrap
import urllib.error
import urllib.parse
import urllib.request

DEFAULT_BASE_URL = "https://api.pulse402.com"
PATH = "/v1/prediction-markets/spreads"
USER_AGENT = "pulse402-examples/spread_scan"
API_LIMIT = 100  # API maximum, so client-side filtering sees as many pairs as possible

EXIT_PAYMENT_REQUIRED = 2
EXIT_AUTH = 3
EXIT_RATE_LIMITED = 4
EXIT_API = 5
EXIT_NETWORK = 6

FEE_MODEL_KEYS = (
    "units",
    "polymarket_taker_fee",
    "kalshi_taker_fee",
    "gross_spread_bps",
    "net_executable_spread_bps",
    "caveat",
)


class ApiError(Exception):
    def __init__(self, message, exit_code):
        super().__init__(message)
        self.exit_code = exit_code


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """Do not follow redirects, so the API key is never forwarded to another host."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def clean(value):
    """Make API text safe for a terminal (no control or escape characters)."""
    return "".join(c if c.isprintable() else " " for c in str(value))


def fmt(value):
    if value is None or value == "":
        return "-"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float):
        return "{:.4f}".format(value).rstrip("0").rstrip(".")
    if isinstance(value, (dict, list)):
        return clean(json.dumps(value))
    return clean(value)


def parse_body(raw):
    try:
        body = json.loads(raw.decode("utf-8"))
    except ValueError:
        return None
    return body if isinstance(body, dict) else None


def error_for_status(status, body, key_sent):
    """Turn a non-200 response into an ApiError with a plain message."""
    body = body or {}
    detail = ": ".join(clean(body[k]) for k in ("error", "message") if body.get(k))
    if status == 402:
        lines = [
            "HTTP 402: this request needs an API key or an x402 payment.",
            "A free key (from https://pulse402.com or POST /v1/free-key) includes 1,000",
            "prediction-market calls per month at 10 requests/min, separate from the",
            "10,000 pump.fun calls per month. When the free pool is used up, the API",
            "falls back to x402 pay-per-call (HTTP 402).",
            "Set the PULSE402_API_KEY environment variable to use a key.",
        ]
        if not key_sent:
            lines.append("No PULSE402_API_KEY was set, so no key was sent.")
        notice = body.get("free_tier_notice")
        if isinstance(notice, dict):
            lines.append("API notice: " + fmt(notice.get("message")))
            lines.append("Reason: " + fmt(notice.get("reason")))
        return ApiError("\n".join(lines), EXIT_PAYMENT_REQUIRED)
    if status == 401:
        return ApiError("HTTP 401: " + (detail or "invalid or revoked API key"), EXIT_AUTH)
    if status == 429:
        message = "HTTP 429: rate limited. Wait a minute and try again."
        if detail:
            message += " (" + detail + ")"
        return ApiError(message, EXIT_RATE_LIMITED)
    return ApiError("HTTP {}: {}".format(status, detail or "request failed"), EXIT_API)


def fetch(base_url, params, api_key, timeout):
    """GET the spreads endpoint and return the decoded JSON object."""
    url = base_url.rstrip("/") + PATH + "?" + urllib.parse.urlencode(params)
    headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
    if api_key:
        # Checked here because urllib would echo a malformed header value in its error.
        if not all("!" <= c <= "~" for c in api_key):
            raise ApiError("PULSE402_API_KEY contains spaces or unsupported characters.", EXIT_AUTH)
        headers["X-API-Key"] = api_key
    try:
        opener = urllib.request.build_opener(NoRedirect)
        request = urllib.request.Request(url, headers=headers)
        try:
            with opener.open(request, timeout=timeout) as response:
                raw = response.read()
        except urllib.error.HTTPError as err:
            raise error_for_status(err.code, parse_body(err.read()), bool(api_key))
    except ApiError:
        raise
    except Exception as err:
        reason = getattr(err, "reason", None) or type(err).__name__
        raise ApiError("Network error: " + clean(reason), EXIT_NETWORK)
    body = parse_body(raw)
    if body is None or not isinstance(body.get("pairs"), list):
        raise ApiError("The API returned an invalid JSON response.", EXIT_API)
    return body


def filter_and_sort(pairs, min_spread=0.0, sort="gap"):
    """Filter on gross_spread_bps and sort descending, nulls last."""
    field = "gross_spread_bps" if sort == "gap" else "net_executable_spread_bps"
    if min_spread > 0:
        pairs = [
            p for p in pairs
            if p.get("gross_spread_bps") is not None and p["gross_spread_bps"] >= min_spread
        ]
    return sorted(pairs, key=lambda p: (p.get(field) is None, -(p.get(field) or 0)))


def truncate(text, width):
    return text if len(text) <= width else text[: width - 3] + "..."


def fmt_fee(value):
    """Per-contract fees can be fractions of a cent; keep up to 6 decimals."""
    if isinstance(value, float):
        return "{:.6f}".format(value).rstrip("0").rstrip(".") or "0"
    return fmt(value)


def quote_pair(pair, venue):
    return fmt(pair.get(venue + "_yes_bid")) + "/" + fmt(pair.get(venue + "_yes_ask"))


def format_table(headers, rows):
    widths = [max(len(row[i]) for row in [headers] + rows) for i in range(len(headers))]
    lines = [headers, ["-" * w for w in widths]] + rows
    return "\n".join(
        "  ".join(cell.ljust(width) for cell, width in zip(line, widths)).rstrip()
        for line in lines
    )


def wrap(label, value):
    return textwrap.fill(
        "{}: {}".format(label, fmt(value)), width=100, subsequent_indent="    "
    )


def render_table(body, pairs):
    """Build the text report for the (already filtered and limited) pairs."""
    returned = len(body["pairs"])
    out = [
        "Pairs shown: {} | returned: {} | total_matching: {}".format(
            len(pairs), returned, fmt(body.get("total_matching"))
        )
    ]
    meta = body.get("collector_meta") or {}
    status = ["{}: {}".format(k, fmt(meta[k])) for k in ("last_run_at", "stale") if k in meta]
    if status:
        out.append("Collector " + " | ".join(status))
    out.append("")

    if pairs:
        headers = [
            "#", "Market", "Category", "Poly YES bid/ask", "Kalshi YES bid/ask",
            "Gap bps", "Net exec bps", "Direction", "Conf", "Min top liq $",
        ]
        fee_keys = ("poly_fee_per_contract", "kalshi_fee_per_contract")
        show_fees = any(p.get(k) is not None for p in pairs for k in fee_keys)
        if show_fees:
            headers += ["Poly fee/contract", "Kalshi fee/contract"]
        rows = []
        for number, p in enumerate(pairs, 1):
            row = [
                str(number),
                truncate(fmt(p.get("poly_title")), 48),
                truncate(fmt(p.get("category")), 16),
                quote_pair(p, "poly"),
                quote_pair(p, "kalshi"),
                fmt(p.get("gross_spread_bps")),
                fmt(p.get("net_executable_spread_bps")),
                fmt(p.get("best_direction")),
                fmt(p.get("match_confidence")),
                fmt(p.get("min_top_liquidity_usd")),
            ]
            if show_fees:
                row += [fmt_fee(p.get(k)) for k in fee_keys]
            rows.append(row)
        out.append(format_table(headers, rows))
    else:
        out.append("No pairs match the filters.")

    inverted = [
        "#{} orientation: {} (Kalshi quotes are aligned to the Polymarket YES side)".format(n, clean(p["orientation"]))
        for n, p in enumerate(pairs, 1)
        if p.get("orientation") not in (None, "", "same")
    ]
    if inverted:
        out += [""] + inverted

    rules = []
    for number, p in enumerate(pairs, 1):
        for key, value in p.items():
            if ("resolution" in key.lower() or "rules" in key.lower()) and value:
                rules.append(wrap("#{} {}".format(number, clean(key)), value))
    if rules:
        out += ["", "Resolution rules:"] + rules

    fee_model = body.get("fee_model") or {}
    fee_lines = [wrap(k, fee_model[k]) for k in FEE_MODEL_KEYS if fee_model.get(k)]
    if fee_lines:
        out += ["", "Fee model:"] + fee_lines

    if body.get("disclaimer"):
        out += ["", clean(body["disclaimer"])]
    return "\n".join(out)


def positive_int(text):
    value = int(text)
    if value < 1:
        raise argparse.ArgumentTypeError("must be 1 or greater")
    return value


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description="Scan matched Polymarket and Kalshi markets for price gaps."
    )
    parser.add_argument(
        "--min-spread", type=float, default=0.0, metavar="BPS",
        help="keep only pairs with gross_spread_bps >= BPS; gross_spread_bps is the "
             "absolute mid-to-mid gap in basis points, 100 bps = 1 cent (default 0, no filter)",
    )
    parser.add_argument("--limit", type=positive_int, default=20, metavar="N",
                        help="rows to print (default 20)")
    parser.add_argument("--category", help="category filter, applied by the API")
    parser.add_argument("--min-confidence", type=float,
                        help="minimum match confidence 0-1, applied by the API (API default 0.65)")
    parser.add_argument("--sort", choices=("gap", "net"), default="gap",
                        help="gap: gross_spread_bps, net: net_executable_spread_bps; "
                             "both descending (default gap)")
    parser.add_argument("--json", action="store_true", help="print the filtered pairs as JSON")
    parser.add_argument("--base-url", default=DEFAULT_BASE_URL,
                        help="API base URL; your key is sent to this host (default %(default)s)")
    parser.add_argument("--timeout", type=float, default=20.0, metavar="SECONDS",
                        help="request timeout (default 20)")
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    # Avoid crashes on consoles that cannot encode some characters in market titles.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(errors="replace")

    params = {"limit": API_LIMIT}
    if args.category:
        params["category"] = args.category
    if args.min_confidence is not None:
        params["min_confidence"] = args.min_confidence

    api_key = os.environ.get("PULSE402_API_KEY", "").strip()
    try:
        body = fetch(args.base_url, params, api_key, args.timeout)
    except ApiError as err:
        print(err, file=sys.stderr)
        return err.exit_code

    total = body.get("total_matching")
    if total is not None and total > len(body["pairs"]):
        print(
            "Note: the API returned {} of {} matching pairs (ranked by net spread); "
            "filtering and sorting cover only those.".format(len(body["pairs"]), total),
            file=sys.stderr,
        )

    pairs = filter_and_sort(body["pairs"], args.min_spread, args.sort)[: args.limit]
    if args.json:
        print(json.dumps(pairs, indent=2))
    else:
        print(render_table(body, pairs))
    return 0


if __name__ == "__main__":
    sys.exit(main())
