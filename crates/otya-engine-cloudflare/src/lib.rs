#![forbid(unsafe_code)]

use std::fmt;
use std::io::Read;
use std::time::Duration;

use otya_engine_deploy::{
    CoverageStatus, Environment, INVENTORY_SCHEMA_VERSION, Inventory, InventoryCoverage,
    ObservedResource, ProviderKind, ResourceKind,
};
use reqwest::StatusCode;
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use thiserror::Error;
use zeroize::Zeroize;

const API_ROOT: &str = "https://api.cloudflare.com/client/v4";
const VERIFY_TOKEN_PATH: &str = "/user/tokens/verify";
const MAX_TOKEN_RESPONSE_BYTES: u64 = 64 * 1024;
const MAX_LIST_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PAGE_COUNT: usize = 50;

const WORKERS_READ_PERMISSION: &str = "Workers Scripts Read";
const D1_READ_PERMISSION: &str = "D1 Read";
const R2_READ_PERMISSION: &str = "Workers R2 Storage Read";
const KV_READ_PERMISSION: &str = "Workers KV Storage Read";
const QUEUES_READ_PERMISSION: &str = "Queues Read";

/// Secret API token held only in memory for the duration of an explicit operation.
pub struct CloudflareApiToken(String);

impl CloudflareApiToken {
    pub fn new(mut value: String) -> Result<Self, CloudflareError> {
        let invalid = value.is_empty()
            || value.len() > 4096
            || !value.is_ascii()
            || value.trim() != value
            || value
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control());

        if invalid {
            value.zeroize();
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

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CloudflareAccount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Error)]
pub enum CloudflareError {
    #[error("Cloudflare API token input is empty, oversized or contains whitespace")]
    InvalidTokenInput,
    #[error("Cloudflare account ID must be a 32-character hexadecimal identifier")]
    InvalidAccountId,
    #[error("could not initialize the Cloudflare API client")]
    ClientBuild(#[source] reqwest::Error),
    #[error("Cloudflare API transport failed")]
    Transport(#[source] reqwest::Error),
    #[error("Cloudflare response body could not be read")]
    ResponseRead(#[source] std::io::Error),
    #[error("Cloudflare response exceeded the configured safety limit")]
    ResponseTooLarge,
    #[error("Cloudflare returned an invalid API response")]
    InvalidResponse(#[source] serde_json::Error),
    #[error("Cloudflare rejected the request (HTTP {status}, error codes: {codes:?})")]
    Rejected { status: u16, codes: Vec<i64> },
    #[error(
        "Cloudflare denied account discovery; check account visibility and the User Memberships Read and Account Settings Read permissions (error codes: {codes:?})"
    )]
    AccountDiscoveryDenied { codes: Vec<i64> },
    #[error("Cloudflare did not return the expected result field")]
    MissingResult,
    #[error("Cloudflare token is {0}; only an active token can be used")]
    TokenNotActive(String),
    #[error("Cloudflare pagination exceeded the safety limit while listing {0}")]
    PaginationLimit(&'static str),
    #[error("Cloudflare pagination did not advance while listing {0}")]
    PaginationStalled(&'static str),
}

#[derive(Debug)]
pub struct CloudflareTokenVerifier {
    client: Client,
}

#[derive(Debug)]
pub struct CloudflareClient {
    client: Client,
    token: CloudflareApiToken,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope<T> {
    success: bool,
    #[serde(default)]
    errors: Vec<ApiError>,
    result: Option<T>,
    #[serde(default)]
    result_info: Option<ResultInfo>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    code: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct ResultInfo {
    total_count: Option<usize>,
    total_pages: Option<usize>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct R2BucketList {
    buckets: Vec<R2Bucket>,
}

#[derive(Debug, Deserialize)]
struct R2Bucket {
    name: String,
}

#[derive(Debug, Deserialize)]
struct WorkerScript {
    id: String,
}

#[derive(Debug, Deserialize)]
struct D1Database {
    name: String,
    uuid: String,
}

#[derive(Debug, Deserialize)]
struct KvNamespace {
    id: String,
    title: String,
}

#[derive(Debug, Deserialize)]
struct Queue {
    queue_name: String,
    queue_id: String,
}

#[derive(Debug, Deserialize)]
struct DurableObjectNamespace {
    id: String,
    name: String,
}

fn build_http_client() -> Result<Client, CloudflareError> {
    Client::builder()
        .timeout(Duration::from_secs(20))
        // Never forward the Authorization header through an unexpected redirect.
        .redirect(Policy::none())
        .user_agent(concat!("otya-engine/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(CloudflareError::ClientBuild)
}

impl CloudflareTokenVerifier {
    pub fn new() -> Result<Self, CloudflareError> {
        Ok(Self {
            client: build_http_client()?,
        })
    }

    /// Verify token status only. This does not validate account or resource scopes.
    pub fn verify(&self, token: &CloudflareApiToken) -> Result<TokenVerification, CloudflareError> {
        let response = self
            .client
            .get(format!("{API_ROOT}{VERIFY_TOKEN_PATH}"))
            .bearer_auth(token.expose())
            .send()
            .map_err(CloudflareError::Transport)?;

        let status = response.status();
        let bytes = read_bounded(response, MAX_TOKEN_RESPONSE_BYTES)?;
        decode_verification(status, &bytes)
    }
}

impl CloudflareClient {
    pub fn new(token: CloudflareApiToken) -> Result<Self, CloudflareError> {
        Ok(Self {
            client: build_http_client()?,
            token,
        })
    }

    /// Verify that Cloudflare accepts this token. Token status is not proof that
    /// the token has access to every account or product resource.
    pub fn verify_token(&self) -> Result<TokenVerification, CloudflareError> {
        let response = self
            .client
            .get(format!("{API_ROOT}{VERIFY_TOKEN_PATH}"))
            .bearer_auth(self.token.expose())
            .send()
            .map_err(CloudflareError::Transport)?;

        let status = response.status();
        let bytes = read_bounded(response, MAX_TOKEN_RESPONSE_BYTES)?;
        decode_verification(status, &bytes)
    }

    /// List accounts visible to the token. This is a read-only API operation.
    pub fn list_accounts(&self) -> Result<Vec<CloudflareAccount>, CloudflareError> {
        match self.list_numbered_pages("/accounts", "accounts", 50) {
            Err(CloudflareError::Rejected { status: 403, codes }) => {
                Err(CloudflareError::AccountDiscoveryDenied { codes })
            }
            result => result,
        }
    }

    /// Build a read-only inventory. Each resource family is checked independently.
    ///
    /// Permission failures and unsupported APIs are recorded in inventory coverage.
    /// They are never represented as an empty resource list with complete coverage.
    pub fn inventory(
        &self,
        account_id: &str,
        environment: Environment,
    ) -> Result<Inventory, CloudflareError> {
        validate_account_id(account_id)?;

        let mut inventory = Inventory {
            schema_version: INVENTORY_SCHEMA_VERSION.to_owned(),
            provider: ProviderKind::Cloudflare,
            account_id: account_id.to_owned(),
            environment,
            coverage: Vec::new(),
            resources: Vec::new(),
        };

        match self.list_workers(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::Worker,
                    WORKERS_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::Worker,
                WORKERS_READ_PERMISSION,
                &error,
            )),
        }

        match self.list_d1_databases(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::D1Database,
                    D1_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::D1Database,
                D1_READ_PERMISSION,
                &error,
            )),
        }

        match self.list_r2_buckets(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::R2Bucket,
                    R2_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::R2Bucket,
                R2_READ_PERMISSION,
                &error,
            )),
        }

        match self.list_kv_namespaces(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::KvNamespace,
                    KV_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::KvNamespace,
                KV_READ_PERMISSION,
                &error,
            )),
        }

        match self.list_queues(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::Queue,
                    QUEUES_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::Queue,
                QUEUES_READ_PERMISSION,
                &error,
            )),
        }

        match self.list_durable_object_namespaces(account_id) {
            Ok(items) => {
                inventory.coverage.push(complete_coverage(
                    ResourceKind::DurableObjectNamespace,
                    WORKERS_READ_PERMISSION,
                ));
                inventory.resources.extend(items);
            }
            Err(error) => inventory.coverage.push(failed_coverage(
                ResourceKind::DurableObjectNamespace,
                WORKERS_READ_PERMISSION,
                &error,
            )),
        }

        // Custom domains require separate zone/route validation and are not
        // treated as complete merely because a Worker script exists.
        inventory.coverage.push(InventoryCoverage {
            kind: ResourceKind::CustomDomain,
            status: CoverageStatus::Unsupported,
            required_permission: None,
            issue_code: None,
        });

        inventory
            .coverage
            .sort_by_key(|item| resource_kind_order(&item.kind));
        inventory.resources.sort_by(|left, right| {
            resource_kind_order(&left.kind)
                .cmp(&resource_kind_order(&right.kind))
                .then_with(|| left.name.cmp(&right.name))
        });

        Ok(inventory)
    }

    fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> Result<(T, Option<ResultInfo>), CloudflareError> {
        let url = format!("{API_ROOT}{path}");
        let mut request = self.client.get(url).bearer_auth(self.token.expose());
        if !query.is_empty() {
            request = request.query(query);
        }
        let response = request.send().map_err(CloudflareError::Transport)?;
        let status = response.status();
        let bytes = read_bounded(response, MAX_LIST_RESPONSE_BYTES)?;
        let envelope: ApiEnvelope<T> =
            serde_json::from_slice(&bytes).map_err(CloudflareError::InvalidResponse)?;

        if !status.is_success() || !envelope.success {
            let codes = envelope
                .errors
                .iter()
                .filter_map(|error| error.code)
                .collect::<Vec<_>>();
            return Err(CloudflareError::Rejected {
                status: status.as_u16(),
                codes,
            });
        }

        let result = envelope.result.ok_or(CloudflareError::MissingResult)?;
        Ok((result, envelope.result_info))
    }

    fn list_numbered_pages<T: DeserializeOwned>(
        &self,
        path: &str,
        label: &'static str,
        per_page: usize,
    ) -> Result<Vec<T>, CloudflareError> {
        let mut collected = Vec::new();

        for page in 1..=MAX_PAGE_COUNT {
            let query = vec![
                ("page".to_owned(), page.to_string()),
                ("per_page".to_owned(), per_page.to_string()),
            ];
            let (mut items, info) = self.get::<Vec<T>>(path, &query)?;
            let page_count = items.len();
            collected.append(&mut items);

            let done = if let Some(total_pages) = info.as_ref().and_then(|info| info.total_pages) {
                page >= total_pages
            } else if let Some(total_count) = info.as_ref().and_then(|info| info.total_count) {
                collected.len() >= total_count || page_count == 0
            } else {
                page_count < per_page
            };

            if done {
                return Ok(collected);
            }
        }

        Err(CloudflareError::PaginationLimit(label))
    }

    fn list_workers(&self, account_id: &str) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/workers/scripts");
        let (items, _) = self.get::<Vec<WorkerScript>>(&path, &[])?;
        Ok(items
            .into_iter()
            .map(|item| ObservedResource {
                kind: ResourceKind::Worker,
                name: item.id.clone(),
                external_id: Some(item.id),
            })
            .collect())
    }

    fn list_d1_databases(
        &self,
        account_id: &str,
    ) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/d1/database");
        let items = self.list_numbered_pages::<D1Database>(&path, "D1 databases", 1000)?;
        Ok(items
            .into_iter()
            .map(|item| ObservedResource {
                kind: ResourceKind::D1Database,
                name: item.name,
                external_id: Some(item.uuid),
            })
            .collect())
    }

    fn list_r2_buckets(&self, account_id: &str) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/r2/buckets");
        let mut collected = Vec::new();
        let mut cursor: Option<String> = None;

        for _ in 0..MAX_PAGE_COUNT {
            let mut query = vec![("per_page".to_owned(), "1000".to_owned())];
            if let Some(value) = &cursor {
                query.push(("cursor".to_owned(), value.clone()));
            }

            let (result, info) = self.get::<R2BucketList>(&path, &query)?;
            collected.extend(result.buckets.into_iter().map(|item| ObservedResource {
                kind: ResourceKind::R2Bucket,
                name: item.name.clone(),
                external_id: Some(item.name),
            }));

            let next_cursor = info
                .and_then(|info| info.cursor)
                .filter(|value| !value.is_empty());
            match next_cursor {
                None => return Ok(collected),
                Some(next) => {
                    if cursor.as_deref() == Some(next.as_str()) {
                        return Err(CloudflareError::PaginationStalled("R2 buckets"));
                    }
                    cursor = Some(next);
                }
            }
        }

        Err(CloudflareError::PaginationLimit("R2 buckets"))
    }

    fn list_kv_namespaces(
        &self,
        account_id: &str,
    ) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/storage/kv/namespaces");
        let items = self.list_numbered_pages::<KvNamespace>(&path, "KV namespaces", 1000)?;
        Ok(items
            .into_iter()
            .map(|item| ObservedResource {
                kind: ResourceKind::KvNamespace,
                name: item.title,
                external_id: Some(item.id),
            })
            .collect())
    }

    fn list_queues(&self, account_id: &str) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/queues");
        let items = self.list_numbered_pages::<Queue>(&path, "Queues", 500)?;
        Ok(items
            .into_iter()
            .map(|item| ObservedResource {
                kind: ResourceKind::Queue,
                name: item.queue_name,
                external_id: Some(item.queue_id),
            })
            .collect())
    }

    fn list_durable_object_namespaces(
        &self,
        account_id: &str,
    ) -> Result<Vec<ObservedResource>, CloudflareError> {
        let path = format!("/accounts/{account_id}/workers/durable_objects/namespaces");
        let items = self.list_numbered_pages::<DurableObjectNamespace>(
            &path,
            "Durable Object namespaces",
            1000,
        )?;
        Ok(items
            .into_iter()
            .map(|item| ObservedResource {
                kind: ResourceKind::DurableObjectNamespace,
                name: item.name,
                external_id: Some(item.id),
            })
            .collect())
    }
}

fn read_bounded(response: Response, max_bytes: u64) -> Result<Vec<u8>, CloudflareError> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        return Err(CloudflareError::ResponseTooLarge);
    }

    let mut bytes = Vec::new();
    response
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(CloudflareError::ResponseRead)?;

    if bytes.len() as u64 > max_bytes {
        return Err(CloudflareError::ResponseTooLarge);
    }

    Ok(bytes)
}

fn decode_verification(
    http_status: StatusCode,
    body: &[u8],
) -> Result<TokenVerification, CloudflareError> {
    let envelope: ApiEnvelope<TokenVerification> =
        serde_json::from_slice(body).map_err(CloudflareError::InvalidResponse)?;

    if !http_status.is_success() || !envelope.success {
        let codes = envelope
            .errors
            .iter()
            .filter_map(|error| error.code)
            .collect::<Vec<_>>();
        return Err(CloudflareError::Rejected {
            status: http_status.as_u16(),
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

fn validate_account_id(value: &str) -> Result<(), CloudflareError> {
    if value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(CloudflareError::InvalidAccountId)
    }
}

fn complete_coverage(kind: ResourceKind, permission: &str) -> InventoryCoverage {
    InventoryCoverage {
        kind,
        status: CoverageStatus::Complete,
        required_permission: Some(permission.to_owned()),
        issue_code: None,
    }
}

fn failed_coverage(
    kind: ResourceKind,
    permission: &str,
    error: &CloudflareError,
) -> InventoryCoverage {
    let (status, issue_code) = match error {
        CloudflareError::Rejected { status: 401, codes } => {
            (CoverageStatus::Unauthorized, codes.first().copied())
        }
        CloudflareError::Rejected { status: 403, codes } => {
            (CoverageStatus::PermissionMissing, codes.first().copied())
        }
        CloudflareError::Rejected { codes, .. } => (CoverageStatus::Failed, codes.first().copied()),
        _ => (CoverageStatus::Failed, None),
    };

    InventoryCoverage {
        kind,
        status,
        required_permission: Some(permission.to_owned()),
        issue_code,
    }
}

fn resource_kind_order(kind: &ResourceKind) -> u8 {
    match kind {
        ResourceKind::Worker => 0,
        ResourceKind::D1Database => 1,
        ResourceKind::R2Bucket => 2,
        ResourceKind::KvNamespace => 3,
        ResourceKind::Queue => 4,
        ResourceKind::DurableObjectNamespace => 5,
        ResourceKind::CustomDomain => 6,
    }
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
        assert!(CloudflareApiToken::new("tökén".to_owned()).is_err());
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

        let result = decode_verification(StatusCode::OK, body).expect("active token");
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
            decode_verification(StatusCode::OK, body),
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
            decode_verification(StatusCode::UNAUTHORIZED, body),
            Err(CloudflareError::Rejected { status: 401, codes }) if codes == vec![10000]
        ));
    }

    #[test]
    fn invalid_account_ids_are_rejected_before_network_use() {
        assert!(validate_account_id("not-an-account").is_err());
        assert!(validate_account_id("00000000000000000000000000000000").is_ok());
    }

    #[test]
    fn account_discovery_permission_error_has_a_specific_hint() {
        let error = CloudflareError::AccountDiscoveryDenied { codes: vec![10000] };
        let message = error.to_string();
        assert!(message.contains("User Memberships Read"));
        assert!(message.contains("Account Settings Read"));
    }

    #[test]
    fn maps_a_missing_permission_to_partial_inventory_coverage() {
        let error = CloudflareError::Rejected {
            status: 403,
            codes: vec![10000],
        };
        let coverage = failed_coverage(ResourceKind::D1Database, D1_READ_PERMISSION, &error);
        assert_eq!(coverage.status, CoverageStatus::PermissionMissing);
        assert_eq!(coverage.required_permission.as_deref(), Some("D1 Read"));
        assert_eq!(coverage.issue_code, Some(10000));
    }
}
