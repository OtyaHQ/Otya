#![forbid(unsafe_code)]

use std::fmt;
use std::io::Read;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use serde::Deserialize;
use thiserror::Error;
use zeroize::Zeroize;

const VERIFY_TOKEN_URL: &str = "https://api.cloudflare.com/client/v4/user/tokens/verify";
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;

/// Secret API token held only in memory for the duration of an explicit operation.
pub struct CloudflareApiToken(String);

impl CloudflareApiToken {
    pub fn new(value: String) -> Result<Self, CloudflareError> {
        if value.is_empty()
            || value.len() > 4096
            || !value.is_ascii()
            || value.trim() != value
            || value
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        {
            return Err(CloudflareError::InvalidTokenInput);
        }

        Ok(Self(value))
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for CloudflareApiToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CloudflareApiToken([REDACTED])")
    }
}

impl Drop for CloudflareApiToken {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct TokenVerification {
    pub id: String,
    pub status: CloudflareTokenStatus,
    pub expires_on: Option<String>,
    pub not_before: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CloudflareTokenStatus {
    Active,
    Disabled,
    Expired,
}

#[derive(Debug, Error)]
pub enum CloudflareError {
    #[error("Cloudflare API token input is empty, oversized or contains whitespace")]
    InvalidTokenInput,
    #[error("could not initialize the Cloudflare API client")]
    ClientBuild(#[source] reqwest::Error),
    #[error("Cloudflare API transport failed")]
    Transport(#[source] reqwest::Error),
    #[error("Cloudflare response body could not be read")]
    ResponseRead(#[source] std::io::Error),
    #[error("Cloudflare response exceeded the 65536-byte safety limit")]
    ResponseTooLarge,
    #[error("Cloudflare returned an invalid token-verification response")]
    InvalidResponse(#[source] serde_json::Error),
    #[error("Cloudflare rejected token verification (HTTP {status}, error codes: {codes:?})")]
    Rejected { status: u16, codes: Vec<i64> },
    #[error("Cloudflare did not return token verification details")]
    MissingResult,
    #[error("Cloudflare token is {0}; only an active token can be used")]
    TokenNotActive(String),
}

#[derive(Debug)]
pub struct CloudflareTokenVerifier {
    client: Client,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope<T> {
    success: bool,
    #[serde(default)]
    errors: Vec<ApiError>,
    result: Option<T>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    code: Option<i64>,
}

impl CloudflareTokenVerifier {
    pub fn new() -> Result<Self, CloudflareError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(Policy::none())
            .user_agent(concat!("otya-engine/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(CloudflareError::ClientBuild)?;

        Ok(Self { client })
    }

    /// Verify token status only. This does not validate account or resource scopes.
    pub fn verify(
        &self,
        token: &CloudflareApiToken,
    ) -> Result<TokenVerification, CloudflareError> {
        let response = self
            .client
            .get(VERIFY_TOKEN_URL)
            .bearer_auth(token.expose())
            .send()
            .map_err(CloudflareError::Transport)?;

        let status = response.status();
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES)
        {
            return Err(CloudflareError::ResponseTooLarge);
        }

        let mut bytes = Vec::new();
        response
            .take(MAX_RESPONSE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(CloudflareError::ResponseRead)?;

        if bytes.len() as u64 > MAX_RESPONSE_BYTES {
            return Err(CloudflareError::ResponseTooLarge);
        }

        decode_verification(status.as_u16(), &bytes)
    }
}

fn decode_verification(
    http_status: u16,
    body: &[u8],
) -> Result<TokenVerification, CloudflareError> {
    let envelope: ApiEnvelope<TokenVerification> =
        serde_json::from_slice(body).map_err(CloudflareError::InvalidResponse)?;

    if !(200..300).contains(&http_status) || !envelope.success {
        let codes = envelope
            .errors
            .iter()
            .filter_map(|error| error.code)
            .collect::<Vec<_>>();
        return Err(CloudflareError::Rejected {
            status: http_status,
            codes,
        });
    }

    let result = envelope.result.ok_or(CloudflareError::MissingResult)?;
    if result.status != CloudflareTokenStatus::Active {
        let status = match result.status {
            CloudflareTokenStatus::Active => "active",
            CloudflareTokenStatus::Disabled => "disabled",
            CloudflareTokenStatus::Expired => "expired",
        };
        return Err(CloudflareError::TokenNotActive(status.to_owned()));
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_debug_output_is_redacted() {
        let token =
            CloudflareApiToken::new("cfut_example_secret".to_owned()).expect("valid token input");
        let rendered = format!("{token:?}");
        assert!(rendered.contains("REDACTED"));
        assert!(!rendered.contains("example_secret"));
    }

    #[test]
    fn token_input_rejects_whitespace_and_oversize_values() {
        assert!(CloudflareApiToken::new("token with spaces".to_owned()).is_err());
        assert!(CloudflareApiToken::new(" token".to_owned()).is_err());
        assert!(CloudflareApiToken::new("x".repeat(4097)).is_err());
    }

    #[test]
    fn accepts_an_active_token_response() {
        let body = br#"{
            "success": true,
            "errors": [],
            "result": {
                "id": "token-id",
                "status": "active",
                "expires_on": null,
                "not_before": null
            }
        }"#;

        let result = decode_verification(200, body).expect("active token");
        assert_eq!(result.id, "token-id");
        assert_eq!(result.status, CloudflareTokenStatus::Active);
    }

    #[test]
    fn rejects_inactive_tokens() {
        let body = br#"{
            "success": true,
            "errors": [],
            "result": {
                "id": "token-id",
                "status": "expired",
                "expires_on": null,
                "not_before": null
            }
        }"#;

        assert!(matches!(
            decode_verification(200, body),
            Err(CloudflareError::TokenNotActive(status)) if status == "expired"
        ));
    }

    #[test]
    fn rejects_api_errors_without_echoing_response_messages() {
        let body = br#"{
            "success": false,
            "errors": [{"code": 10000, "message": "invalid token"}],
            "result": null
        }"#;

        assert!(matches!(
            decode_verification(401, body),
            Err(CloudflareError::Rejected { status: 401, codes }) if codes == vec![10000]
        ));
    }
}
