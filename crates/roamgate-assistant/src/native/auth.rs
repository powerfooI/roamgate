//! API key sign-in and the Codex and Kimi device-code flows. Refresh tokens only go
//! to the fixed issuer, never to a configurable inference URL.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

use super::models::Settings;
use super::transport::client;
use super::{Result, error, text};
use crate::driver::LoginInteraction;

const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const ISSUER: &str = "https://auth.openai.com";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

async fn token(fields: &[(&str, &str)], old: &Value) -> Result<Value> {
    let response = client()?
        .post(format!("{ISSUER}/oauth/token"))
        .form(fields)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| error("Codex sign-in failed"))?;
    let value: Value = response
        .json()
        .await
        .map_err(|_| error("Invalid Codex login response"))?;
    let access = value["access_token"]
        .as_str()
        .ok_or_else(|| error("Missing Codex token"))?;
    let claims = access
        .split('.')
        .nth(1)
        .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
        .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
        .unwrap_or_default();
    Ok(
        json!({"type":"oauth","access":access,"refresh":value.get("refresh_token").unwrap_or(&old["refresh"]),"expires":now()+value["expires_in"].as_u64().unwrap_or(3600).min(86400)*1000,"accountId":claims["https://api.openai.com/auth"].get("chatgpt_account_id").unwrap_or(&old["accountId"])}),
    )
}

pub(super) async fn refresh(settings: &Settings, provider: &str) -> Result<()> {
    let cred = settings.credential(provider);
    if !matches!(provider, "openai-codex" | "kimi-coding")
        || cred["type"] != "oauth"
        || cred["expires"].as_u64().is_none_or(|t| t > now() + 60_000)
    {
        return Ok(());
    }
    if provider == "kimi-coding" {
        let result = kimi_request(
            "token",
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", text(cred, "refresh")),
            ],
        )
        .await?;
        return settings.store(provider, kimi_token(&result)?);
    }
    let updated = token(
        &[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("refresh_token", text(cred, "refresh")),
        ],
        cred,
    )
    .await?;
    settings.store(provider, updated)
}

pub(super) async fn device(interaction: &dyn LoginInteraction) -> Result<Value> {
    let client = client()?;
    let url = format!("{ISSUER}/api/accounts/deviceauth");
    let response = client
        .post(format!("{url}/usercode"))
        .json(&json!({"client_id":CLIENT_ID}))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| error("Cannot start Codex sign-in"))?;
    let device: Value = response
        .json()
        .await
        .map_err(|_| error("Invalid device code"))?;
    let code = text(&device, "user_code");
    if code.is_empty() || text(&device, "device_auth_id").is_empty() {
        return Err(error("Invalid device code"));
    }
    interaction.event(json!({"type":"device_code","userCode":code,"verificationUri":format!("{ISSUER}/codex/device")}));
    let interval = device["interval"]
        .as_u64()
        .or_else(|| text(&device, "interval").parse().ok())
        .unwrap_or(5)
        .clamp(2, 60);
    for _ in 0..900 / interval {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        let response = client
            .post(format!("{url}/token"))
            .json(&json!({"device_auth_id":device["device_auth_id"],"user_code":code}))
            .send()
            .await
            .map_err(|_| error("Codex sign-in failed"))?;
        if matches!(response.status().as_u16(), 403 | 404) {
            continue;
        }
        if !response.status().is_success() {
            return Err(error("Codex sign-in failed"));
        }
        let result: Value = response
            .json()
            .await
            .map_err(|_| error("Invalid device login response"))?;
        return token(
            &[
                ("grant_type", "authorization_code"),
                ("client_id", CLIENT_ID),
                ("code", text(&result, "authorization_code")),
                ("code_verifier", text(&result, "code_verifier")),
                (
                    "redirect_uri",
                    "https://auth.openai.com/deviceauth/callback",
                ),
            ],
            &Value::Null,
        )
        .await;
    }
    Err(error("Codex sign-in expired"))
}

async fn kimi_request(path: &str, fields: &[(&str, &str)]) -> Result<Value> {
    let mut form = fields.to_vec();
    form.push(("client_id", "17e5f671-d194-4dfb-9706-5516cb48c098"));
    let response = client()?
        .post(format!("https://auth.kimi.com/api/oauth/{path}"))
        .timeout(Duration::from_secs(30))
        .form(&form)
        .send()
        .await
        .map_err(|_| error("Kimi sign-in failed"))?;
    let success = response.status().is_success();
    let value: Value = response
        .json()
        .await
        .map_err(|_| error("Invalid Kimi response"))?;
    if !success && !matches!(text(&value, "error"), "authorization_pending" | "slow_down") {
        return Err(error("Kimi sign-in failed"));
    }
    Ok(value)
}

fn kimi_token(v: &Value) -> Result<Value> {
    let lifetime = v["expires_in"].as_u64().unwrap_or(0);
    if lifetime == 0 || text(v, "access_token").is_empty() || text(v, "refresh_token").is_empty() {
        return Err(error("Invalid Kimi credentials"));
    }
    Ok(json!({
        "type":"oauth", "access":v["access_token"], "refresh":v["refresh_token"],
        "expires":now()+lifetime.min(86400)*1000
    }))
}

pub(super) async fn kimi_device(interaction: &dyn LoginInteraction) -> Result<Value> {
    let device = kimi_request("device_authorization", &[]).await?;
    let code = text(&device, "user_code");
    let url = text(&device, "verification_uri");
    let secret = text(&device, "device_code");
    if code.is_empty() || secret.is_empty() || !url.starts_with("https://") {
        return Err(error("Invalid Kimi device code"));
    }
    interaction.event(json!({"type":"device_code","userCode":code,"verificationUri":url}));
    let mut delay = device["interval"].as_u64().unwrap_or(5).clamp(1, 60);
    let expires = device["expires_in"].as_u64().unwrap_or(900).min(900);
    let poll = async {
        loop {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            let result = kimi_request(
                "token",
                &[
                    ("device_code", secret),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            )
            .await?;
            match text(&result, "error") {
                "authorization_pending" => continue,
                "slow_down" => delay += 5,
                _ => return kimi_token(&result),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(expires), poll)
        .await
        .map_err(|_| error("Kimi sign-in expired"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kimi_needs_a_full_access_and_refresh_pair() {
        assert!(kimi_token(&json!({"access_token":"access","expires_in":300})).is_err());
        let result = kimi_token(
            &json!({"access_token":"access","refresh_token":"refresh","expires_in":300}),
        )
        .unwrap();
        assert_eq!(result["type"], "oauth");
        assert_eq!(result["access"], "access");
        assert_eq!(result["refresh"], "refresh");
        assert!(result["expires"].as_u64().unwrap() > now());
    }
}
