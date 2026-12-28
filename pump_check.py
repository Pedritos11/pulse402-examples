#!/usr/bin/env python3
"""Pump.fun regime and gatekeeper check using the Pulse402 API.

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
USER_AGENT = "pulse402-examples/pump_check"

EXIT_PAYMENT_REQUIRED = 2
EXIT_AUTH = 3
EXIT_RATE_LIMITED = 4
EXIT_API = 5
EXIT_NETWORK = 6

REGIME_FIELDS = (
    "regime_status",
    "explanation",
    "observed_at",
    "pump_creates_1h",
    "pump_grads_1h",
    "grad_rate_1h",
    "share_alive_30m",
    "grads_1h_p25_14d",
    "grads_1h_p75_14d",
    "median_grad_ath_x_last20",
    "sol_usd",
    "cache_built_at",
)


class ApiError(Exception):
    def __init__(self, message, exit_code, status=None, body=None):
        super().__init__(message)
        self.exit_code = exit_code
        self.status = status
        self.body = body or {}


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """Do not follow redirects, so the API key is never forwarded to another host."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def clean(value):
    """Make API text safe for a terminal. Token names are set by their creators."""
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
            "A free key (from https://pulse402.com or POST /v1/free-key) includes 10,000",
            "pump.fun calls per month at 30 requests/min, separate from the 1,000",
            "prediction-market calls per month. When the free pool is used up, the API",
            "falls back to x402 pay-per-call (HTTP 402).",
            "Set the PULSE402_API_KEY environment variable to use a key.",
        ]
        if not key_sent:
            lines.append("No PULSE402_API_KEY was set, so no key was sent.")
        notice = body.get("free_tier_notice")
        if isinstance(notice, dict):
            lines.append("API notice: " + fmt(notice.get("message")))
            lines.append("Reason: " + fmt(notice.get("reason")))
        message, code = "\n".join(lines), EXIT_PAYMENT_REQUIRED
    elif status == 401:
        message, code = "HTTP 401: " + (detail or "invalid or revoked API key"), EXIT_AUTH
    elif status == 429:
        message, code = "HTTP 429: rate limited. Wait a minute and try again.", EXIT_RATE_LIMITED
        if detail:
            message += " (" + detail + ")"
    else:
        message, code = "HTTP {}: {}".format(status, detail or "request failed"), EXIT_API
    return ApiError(message, code, status, body)


def fetch(base_url, path, api_key, timeout):
    """GET one endpoint and return the decoded JSON object."""
    headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
    if api_key:
        # Checked here because urllib would echo a malformed header value in its error.
        if not all("!" <= c <= "~" for c in api_key):
            raise ApiError("PULSE402_API_KEY contains spaces or unsupported characters.", EXIT_AUTH)
        headers["X-API-Key"] = api_key
    try:
        opener = urllib.request.build_opener(NoRedirect)
        request = urllib.request.Request(base_url.rstrip("/") + path, headers=headers)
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
    if body is None:
        raise ApiError("The API returned an invalid JSON response.", EXIT_API)
    return body


def wrap(label, value, indent=""):
    return textwrap.fill(
        "{}: {}".format(label, fmt(value)),
        width=100,
        initial_indent=indent,
        subsequent_indent=indent + "    ",
    )


def render_regime(body):
    lines = ["Pump.fun regime"]
    lines += [wrap(key, body.get(key), "  ") for key in REGIME_FIELDS]
    if body.get("disclaimer"):
        lines.append("  " + clean(body["disclaimer"]))
    return "\n".join(lines)


def render_gatekeeper(body):
    launch = body.get("launch") or {}
    coverage = body.get("coverage") or {}
    lines = [
        "Gatekeeper " + fmt(body.get("mint")),
        wrap("name", launch.get("name"), "  "),
        wrap("symbol", launch.get("symbol"), "  "),
    ]
    for key in ("verdict", "risk_score", "data_status", "verdict_basis"):
        lines.append(wrap(key, body.get(key), "  "))
    reasons = body.get("reasons") or []
    lines.append("  reasons:" if reasons else "  reasons: -")
    lines += [wrap("-", reason, "    ").replace("-: ", "- ", 1) for reason in reasons]
    lines.append(wrap("coverage data_status", coverage.get("data_status"), "  "))
    lines.append(wrap("coverage notes", coverage.get("notes"), "  "))
    if body.get("disclaimer"):
        lines.append("  " + clean(body["disclaimer"]))
    return "\n".join(lines)


def render_mint_error(mint, body):
    """Text for a mint that is invalid or not in the cache."""
    lines = ["Gatekeeper " + clean(mint), wrap(fmt(body.get("error")), body.get("message"), "  ")]
    coverage = body.get("coverage") or {}
    if coverage.get("notes"):
        lines.append(wrap("coverage notes", coverage["notes"], "  "))
    return "\n".join(lines)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description="Show the pump.fun market regime and gatekeeper results."
    )
    parser.add_argument("mints", nargs="*", metavar="MINT", help="token mint addresses")
    parser.add_argument("--no-regime", action="store_true",
                        help="with mint addresses, do not request the regime")
    parser.add_argument("--json", action="store_true", help="print the raw JSON responses")
    parser.add_argument("--base-url", default=DEFAULT_BASE_URL,
                        help="API base URL; your key is sent to this host (default %(default)s)")
    parser.add_argument("--timeout", type=float, default=20.0, metavar="SECONDS",
                        help="request timeout (default 20)")
    return parser.parse_args(argv)


def run(args, api_key, emit):
    """Make the requests, passing each (body, text) result to emit. Returns the exit code."""
    exit_code = 0
    if not args.mints or not args.no_regime:
        body = fetch(args.base_url, "/v1/pump-regime", api_key, args.timeout)
        emit(body, render_regime(body))
    for mint in args.mints:
        path = "/v1/gatekeeper/" + urllib.parse.quote(mint, safe="")
        try:
            body = fetch(args.base_url, path, api_key, args.timeout)
        except ApiError as err:
            error = err.body.get("error")
            if (err.status, error) == (400, "invalid_mint"):
                exit_code = EXIT_API
            elif (err.status, error) != (404, "mint_not_found"):
                raise
            emit(err.body, render_mint_error(mint, err.body))
            continue
        emit(body, render_gatekeeper(body))
    return exit_code


def main(argv=None):
    args = parse_args(argv)
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(errors="replace")

    bodies = []

    def emit(body, text):
        if args.json:
            bodies.append(body)
        else:
            print(text + "\n")

    api_key = os.environ.get("PULSE402_API_KEY", "").strip()
    failure = None
    try:
        exit_code = run(args, api_key, emit)
    except ApiError as err:
        failure, exit_code = err, err.exit_code

    # One JSON object without mints, a list with mints. Partial results are kept on failure.
    if bodies:
        print(json.dumps(bodies if args.mints else bodies[0], indent=2))
    if failure:
        sys.stdout.flush()
        print(failure, file=sys.stderr)
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
