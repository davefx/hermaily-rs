//! Verification and parsing of Hermaily webhooks.
//!
//! Hermaily signs every webhook, in every format you can choose in the dashboard, with
//! `X-Hermaily-Signature: t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>." + raw body)>`. Verify it over
//! the raw body, exactly as received (before any JSON parsing), then read the native format with [`parse`].
//!
//! ```
//! use hermaily::webhook::{EventType, Webhook, WebhookError};
//!
//! fn handle(raw_body: &[u8], signature: &str) -> u16 {
//!     let webhook = Webhook::new("hmwh_your_secret");
//!     let event = match webhook.verify_and_parse(raw_body, signature) {
//!         Ok(event) => event,
//!         Err(WebhookError::InvalidPayload(_)) => return 400,
//!         Err(_) => return 401,
//!     };
//!     if event.event_type == EventType::Bounce {
//!         // event.recipient, event.data["diagnostic"], event.message.metadata["order_id"] ...
//!     }
//!     204
//! }
//! # let body = br#"{"id":"1","type":"bounce","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#;
//! # let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
//! # let header = Webhook::new("hmwh_your_secret").sign(body, now);
//! # assert_eq!(handle(body, &header), 204);
//! # assert_eq!(handle(body, "t=1,v1=00"), 401);
//! ```
//!
//! Delivery is at least once: use [`WebhookEvent::id`] to discard duplicates.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::Sha256;
use subtle::ConstantTimeEq;

pub use crate::types::{EventType, Stream};

/// Name of the signature header.
pub const SIGNATURE_HEADER: &str = "X-Hermaily-Signature";

/// Default maximum age (or clock skew) of a signature: 5 minutes.
pub const DEFAULT_TOLERANCE: Duration = Duration::from_secs(300);

/// Why a webhook was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookError {
    /// The webhook secret is empty: nothing can be verified with it.
    #[error("the Hermaily webhook secret is empty")]
    EmptySecret,
    /// The header is missing, or lacks a numeric `t` or a `v1`.
    #[error("the X-Hermaily-Signature header is missing or malformed")]
    MalformedSignature,
    /// The timestamp is further from now than the tolerance.
    #[error("the webhook signature timestamp is outside the tolerance window")]
    Expired,
    /// No `v1` matches the body and the secret.
    #[error("the webhook signature does not match")]
    SignatureMismatch,
    /// The body is not a webhook event in the native format.
    #[error("invalid webhook payload: {0}")]
    InvalidPayload(String),
}

/// Verifier of Hermaily webhooks, holding the secret and the timestamp tolerance.
#[derive(Clone)]
pub struct Webhook {
    secret: String,
    tolerance: Duration,
}

impl fmt::Debug for Webhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Webhook")
            .field("secret", &"<redacted>")
            .field("tolerance", &self.tolerance)
            .finish()
    }
}

impl Webhook {
    /// A verifier with the webhook's secret (shown in the dashboard) and the default tolerance of 5 minutes.
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            secret: secret.into(),
            tolerance: DEFAULT_TOLERANCE,
        }
    }

    /// Maximum age (or clock skew) of a signature, at second precision. [`Duration::ZERO`] disables the check.
    #[must_use]
    pub fn tolerance(mut self, tolerance: Duration) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// Verifies the `X-Hermaily-Signature` header against the raw body, with the current time.
    pub fn verify(&self, payload: &[u8], signature_header: &str) -> Result<(), WebhookError> {
        self.verify_at(payload, signature_header, unix_now())
    }

    /// Like [`verify`](Self::verify), reading the header from an [`http::HeaderMap`] (axum, hyper, reqwest...).
    pub fn verify_headers(&self, payload: &[u8], headers: &http::HeaderMap) -> Result<(), WebhookError> {
        let value = headers
            .get(SIGNATURE_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        self.verify(payload, value)
    }

    /// Like [`verify`](Self::verify), with `now` in Unix seconds (for tests).
    pub fn verify_at(&self, payload: &[u8], signature_header: &str, now: u64) -> Result<(), WebhookError> {
        if self.secret.is_empty() {
            return Err(WebhookError::EmptySecret);
        }
        let mut timestamp = None;
        let mut signatures = Vec::new();
        for part in signature_header.split(',') {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let (key, value) = (key.trim(), value.trim());
            if key == "t" && !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
                // Un número que no cabe en u64 se trata como cabecera mal formada.
                timestamp = value.parse::<u64>().ok();
            } else if key == "v1" && !value.is_empty() {
                signatures.push(value);
            }
        }
        let Some(timestamp) = timestamp else {
            return Err(WebhookError::MalformedSignature);
        };
        if signatures.is_empty() {
            return Err(WebhookError::MalformedSignature);
        }

        let tolerance = self.tolerance.as_secs();
        if tolerance > 0 && now.abs_diff(timestamp) > tolerance {
            return Err(WebhookError::Expired);
        }

        let expected = self.compute(payload, timestamp);
        // Comparación en tiempo constante de las cadenas hexadecimales en minúsculas, como hash_equals en PHP.
        let mut matched = subtle::Choice::from(0);
        for sig in signatures {
            matched |= expected.as_bytes().ct_eq(sig.as_bytes());
        }
        if bool::from(matched) {
            Ok(())
        } else {
            Err(WebhookError::SignatureMismatch)
        }
    }

    /// `true` if [`verify`](Self::verify) succeeds.
    pub fn is_valid(&self, payload: &[u8], signature_header: &str) -> bool {
        self.verify(payload, signature_header).is_ok()
    }

    /// `true` if [`verify_at`](Self::verify_at) succeeds.
    pub fn is_valid_at(&self, payload: &[u8], signature_header: &str, now: u64) -> bool {
        self.verify_at(payload, signature_header, now).is_ok()
    }

    /// Verifies the signature and then parses the body with [`parse`].
    pub fn verify_and_parse(&self, payload: &[u8], signature_header: &str) -> Result<WebhookEvent, WebhookError> {
        self.verify(payload, signature_header)?;
        parse(payload)
    }

    /// Like [`verify_and_parse`](Self::verify_and_parse), with `now` in Unix seconds (for tests).
    pub fn verify_and_parse_at(
        &self,
        payload: &[u8],
        signature_header: &str,
        now: u64,
    ) -> Result<WebhookEvent, WebhookError> {
        self.verify_at(payload, signature_header, now)?;
        parse(payload)
    }

    /// The header Hermaily would send for this body at `timestamp` (Unix seconds), to test your own endpoint.
    pub fn sign(&self, payload: &[u8], timestamp: u64) -> String {
        format!("t={timestamp},v1={}", self.compute(payload, timestamp))
    }

    fn compute(&self, payload: &[u8], timestamp: u64) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.secret.as_bytes()).expect("HMAC accepts keys of any length");
        mac.update(timestamp.to_string().as_bytes());
        mac.update(b".");
        mac.update(payload);
        hex_lower(&mac.finalize().into_bytes())
    }
}

/// Verifies `signature_header` (the value of `X-Hermaily-Signature`) against the raw body, with the current
/// time. A `tolerance` of [`Duration::ZERO`] disables the timestamp check.
///
/// Shorthand for `Webhook::new(secret).tolerance(tolerance).verify(payload, signature_header)`.
pub fn verify(payload: &[u8], signature_header: &str, secret: &str, tolerance: Duration) -> Result<(), WebhookError> {
    Webhook::new(secret)
        .tolerance(tolerance)
        .verify(payload, signature_header)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[usize::from(b >> 4)] as char);
        s.push(HEX[usize::from(b & 0x0f)] as char);
    }
    s
}

/// One event of Hermaily's native webhook format (`WebhookEvent` in the contract).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WebhookEvent {
    /// Event id. The same event delivered twice keeps its id.
    pub id: String,
    /// Event type; [`EventType::Other`] for a type this version does not know yet.
    #[serde(rename = "type")]
    pub event_type: EventType,
    /// When it happened (RFC 3339).
    pub occurred_at: String,
    /// The message the event refers to.
    #[serde(default)]
    pub message: WebhookMessage,
    /// Recipient the event refers to, if any.
    #[serde(default)]
    pub recipient: Option<String>,
    /// Details that depend on the type: `smtp_response`, `remote_mta_ip` (delivery); `bounce_type`,
    /// `diagnostic`, `permanent` (bounce); `url` (click); `first` (first open or click)...
    #[serde(default)]
    pub data: Map<String, Value>,
}

/// The message an event refers to (`message` in the webhook body). Missing fields are left empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WebhookMessage {
    /// Message id.
    #[serde(default)]
    pub id: String,
    /// Sender.
    #[serde(default)]
    pub from: String,
    /// Recipients.
    #[serde(default)]
    pub to: Vec<String>,
    /// Subject.
    #[serde(default)]
    pub subject: String,
    /// Every tag of the message, in order. Filled from the deprecated `tag` when only that one is present.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Your own data, as sent in [`Email::metadata`](crate::Email::metadata).
    #[serde(default)]
    pub metadata: Map<String, Value>,
    /// Sending stream.
    #[serde(default)]
    pub stream: Option<Stream>,
}

/// Parses a webhook body in the native format. It does not check the signature: use
/// [`Webhook::verify_and_parse`] for that.
pub fn parse(payload: &[u8]) -> Result<WebhookEvent, WebhookError> {
    #[derive(Deserialize)]
    struct RawMessage {
        #[serde(flatten)]
        message: WebhookMessage,
        #[serde(default)]
        tag: Option<String>,
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(flatten)]
        event: WebhookEvent,
        #[serde(default)]
        message: Option<RawMessage>,
    }

    let value: Value =
        serde_json::from_slice(payload).map_err(|e| WebhookError::InvalidPayload(format!("not valid JSON: {e}")))?;
    if !value.is_object() {
        return Err(WebhookError::InvalidPayload("the body is not a JSON object".into()));
    }
    let raw: Raw = serde_json::from_value(value).map_err(|e| WebhookError::InvalidPayload(e.to_string()))?;
    let mut event = raw.event;
    if let Some(m) = raw.message {
        event.message = m.message;
        if event.message.tags.is_empty() {
            if let Some(tag) = m.tag.filter(|t| !t.is_empty()) {
                event.message.tags.push(tag);
            }
        }
    }
    Ok(event)
}
