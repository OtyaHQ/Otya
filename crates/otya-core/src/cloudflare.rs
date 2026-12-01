use std::fmt;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use serde::Deserialize;
use thiserror::Error;
use zeroize::Zeroize;

const VERIFY_TOKEN_URL: &str = "https://api.cloudflare.com/client/v4/user/tokens/verify";

/// In-memory API token wrapper. Debug output is always redacted and the buffer is
/// zeroized when the wrapper is dropped. The caller remains responsible for secure input.
pub struct CloudflareApiToken(String);

impl CloudflareApiToken {
    pub fn new(value: String) -> Result<Self, CloudflareError> {
        if value.is_empty()
            || value.trim() != value
            || value.bytes().any(|byte| byte.is_ascii_whitespace())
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
    #[error("Cloudflare API token input is empty or contains whitespace")]
    InvalidTokenInput,
    #[error("could not build the Cloudflare API client")]
    ClientBuild(#[source] reqwest::Error),
    #[error("Cloudflare API transport failed")]
    Transport(#[source] reqwest::Error),
    #[error("Cloudflare returned an invalid token-verification response")]
    InvalidResponse(#[source] serde_json::Error),
    #[error("Cloudflare rejected token verification (HTTP {status}): {details}")]
    Rejected { status: u16, details: String },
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
    message: String,
}

impl CloudflareTokenVerifier {
    pub fn new() -> Result<Self, CloudflareError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            // Do not forward an authorization header through an unexpected redirect.
            .redirect(Policy::none())
            .user_agent(concat!("otya-engine/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(CloudflareError::ClientBuild)?;

        Ok(Self { client })
    }

    /// Verify token validity only. This does not prove that the token has the
    /// account/resource permissions required by a particular deployment manifest.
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
        let body = response.text().map_err(CloudflareError::Transport)?;
        let envelope: ApiEnvelope<TokenVerification> =
            serde_json::from_str(&body).map_err(CloudflareError::InvalidResponse)?;

        if !status.is_success() || !envelope.success {
            let details = if envelope.errors.is_empty() {
                "Cloudflare did not accept the verification request".to_owned()
            } else {
                envelope
                    .errors
                    .iter()
                    .map(|error| match error.code {
                        Some(code) => format!("{code}: {}", error.message),
                        None => error.message.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            };

            return Err(CloudflareError::Rejected {
                status: status.as_u16(),
                details,
            });
        }

        let result = envelope.result.ok_or(CloudflareError::MissingResult)?;
        if result.status != CloudflareTokenStatus::Active {
            return Err(CloudflareError::TokenNotActive(
                format!("{:?}", result.status).to_lowercase(),
            ));
        }

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_debug_is_redacted() {
        let token =
            CloudflareApiToken::new("cfut_example_secret".to_owned()).expect("valid token");
        let rendered = format!("{token:?}");
        assert!(rendered.contains("REDACTED"));
        assert!(!rendered.contains("example_secret"));
    }

    #[test]
    fn token_rejects_whitespace() {
        assert!(CloudflareApiToken::new("token with spaces".to_owned()).is_err());
        assert!(CloudflareApiToken::new(" token".to_owned()).is_err());
    }
}
