//! HTTP client for Pulse402. Used only by the background refresher.

use crate::types::{DeployerResponse, GatekeeperResponse};
use anyhow::{anyhow, Context};
use reqwest::{redirect::Policy, Client, StatusCode};
use serde::de::DeserializeOwned;
use std::time::Duration;

pub const DEFAULT_BASE_URL: &str = "https://api.pulse402.com";
const USER_AGENT: &str = "pulse402-examples/sol_trade_sdk_risk_gate";

#[derive(Clone)]
pub struct Pulse402Client {
    http: Client,
    base_url: String,
    api_key: Option<String>,
}

#[derive(Debug)]
pub struct GatekeeperFetch {
    pub status: u16,
    pub body: GatekeeperResponse,
    pub not_found: bool,
}

impl Pulse402Client {
    pub fn new(base_url: impl Into<String>, api_key: Option<String>) -> anyhow::Result<Self> {
        if let Some(key) = api_key.as_deref() {
            if !key.bytes().all(|c| (b'!'..=b'~').contains(&c)) {
                return Err(anyhow!(
                    "PULSE402_API_KEY contains spaces or unsupported characters"
                ));
            }
        }
        let http = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .redirect(Policy::none())
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key,
        })
    }

    pub async fn gatekeeper(&self, mint: &str) -> anyhow::Result<GatekeeperFetch> {
        let path = format!("/v1/gatekeeper/{}", urlencoding_mint(mint));
        let (status, body) = self.get_json::<GatekeeperResponse>(&path).await?;
        let not_found = status == StatusCode::NOT_FOUND;
        if status != StatusCode::OK && !not_found {
            return Err(anyhow!("gatekeeper {mint} returned HTTP {status}"));
        }
        Ok(GatekeeperFetch {
            status: status.as_u16(),
            body,
            not_found,
        })
    }

    pub async fn deployer(&self, wallet: &str) -> anyhow::Result<DeployerResponse> {
        let path = format!("/v1/deployer/{}", urlencoding_mint(wallet));
        let (status, body) = self.get_json::<DeployerResponse>(&path).await?;
        if status != StatusCode::OK {
            return Err(anyhow!("deployer {wallet} returned HTTP {status}"));
        }
        Ok(body)
    }

    async fn get_json<T: DeserializeOwned + Default>(
        &self,
        path: &str,
    ) -> anyhow::Result<(StatusCode, T)> {
        let url = format!("{}{path}", self.base_url);
        let mut request = self.http.get(&url).header("Accept", "application/json");
        if let Some(key) = self.api_key.as_deref() {
            request = request.header("X-API-Key", key);
        }
        let response = request
            .send()
            .await
            .with_context(|| format!("network error calling {url}"))?;
        let status = response.status();
        if status == StatusCode::PAYMENT_REQUIRED {
            return Err(anyhow!(
                "HTTP 402: Pulse402 needs an API key or x402 payment. Set PULSE402_API_KEY."
            ));
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(anyhow!("HTTP 401: invalid or revoked API key"));
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(anyhow!("HTTP 429: rate limited"));
        }
        let bytes = response
            .bytes()
            .await
            .with_context(|| format!("failed to read body from {url}"))?;
        if status == StatusCode::NOT_FOUND {
            let body = serde_json::from_slice(&bytes).unwrap_or_else(|err| {
                tracing::error!(url = %url, error = %err, "404 body was not valid JSON");
                T::default()
            });
            return Ok((status, body));
        }
        if !status.is_success() {
            return Err(anyhow!("HTTP {status} from {url}"));
        }
        let body =
            serde_json::from_slice(&bytes).with_context(|| format!("invalid JSON from {url}"))?;
        Ok((status, body))
    }
}

fn urlencoding_mint(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
