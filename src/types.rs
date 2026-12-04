//! Tipos de petición y de respuesta de la API `/v1`, con los nombres de campo del contrato
//! (`SendRequest`, `Accepted`, `Message`, `KeyDomain`, `ContactRequest` en openapi.yaml).

use std::collections::BTreeMap;
use std::fmt;

use base64::Engine as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Enumeración de cadenas del contrato que no rompe con valores nuevos: lo desconocido va en `Other`.
macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $( $(#[$vmeta:meta])* $variant:ident => $value:literal, )+ }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
            /// A value this version of the crate does not know yet, kept as received.
            Other(String),
        }

        impl $name {
            /// The value as it appears in the API.
            pub fn as_str(&self) -> &str {
                match self {
                    $( Self::$variant => $value, )+
                    Self::Other(s) => s,
                }
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                match s {
                    $( $value => Self::$variant, )+
                    other => Self::Other(other.to_string()),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                Ok(Self::from(s.as_str()))
            }
        }
    };
}

string_enum! {
    /// Sending stream of a message.
    ///
    /// The API also accepts synonyms (`outbound`, `tx`, `broadcasts`, `bulk`, `marketing`), which can be sent
    /// with [`Stream::Other`].
    pub enum Stream {
        /// `transactional`, the default.
        Transactional => "transactional",
        /// `broadcast`: one recipient per message, unsubscribe headers added by Hermaily. Paid plans only.
        Broadcast => "broadcast",
    }
}

string_enum! {
    /// `status` of an accepted message.
    pub enum AcceptedStatus {
        /// It will be sent.
        Queued => "queued",
        /// A broadcast message with links to domains on blocklists, held for manual review.
        Held => "held",
        /// Every recipient is on the suppression list: nothing is sent.
        Suppressed => "suppressed",
    }
}

string_enum! {
    /// Current status of a message. It only moves forward.
    pub enum MessageStatus {
        /// Waiting to be sent.
        Queued => "queued",
        /// Being sent.
        Sending => "sending",
        /// It has left Hermaily.
        Sent => "sent",
        /// Temporary failure, still retrying.
        Deferred => "deferred",
        /// The receiving server accepted it.
        Delivered => "delivered",
        /// Held for manual review.
        Held => "held",
        /// Every recipient was suppressed.
        Suppressed => "suppressed",
        /// Refused before sending.
        Rejected => "rejected",
        /// Could not be sent.
        Failed => "failed",
        /// Rejected by the receiving server.
        Bounced => "bounced",
        /// Marked as spam.
        Complained => "complained",
    }
}

string_enum! {
    /// Type of a message event, in [`MessageEvent`] and in webhooks.
    pub enum EventType {
        /// It has left Hermaily towards the receiving server.
        Send => "send",
        /// Accepted by the receiving server.
        Delivery => "delivery",
        /// Temporary failure, still retrying.
        DeliveryDelay => "delivery_delay",
        /// Rejected by the receiving server (permanent bounces suppress the address).
        Bounce => "bounce",
        /// Marked as spam (suppresses the address).
        Complaint => "complaint",
        /// Refused before sending.
        Reject => "reject",
        /// Opened (only with open tracking).
        Open => "open",
        /// A link was clicked (only with click tracking).
        Click => "click",
        /// The message could not be rendered.
        RenderingFailure => "rendering_failure",
        /// The recipient used the unsubscribe link.
        Unsubscribe => "unsubscribe",
    }
}

string_enum! {
    /// Status of the account a key belongs to.
    pub enum AccountStatus {
        /// Until the account is approved: everything can be set up, but nothing is sent.
        Pending => "pending",
        /// Can send.
        Active => "active",
        /// Paused.
        Paused => "paused",
        /// Suspended.
        Suspended => "suspended",
        /// Closed.
        Closed => "closed",
    }
}

string_enum! {
    /// Error code of the native API (`error.code`).
    pub enum ErrorCode {
        /// Missing or invalid API key (401).
        Unauthorized => "unauthorized",
        /// The account or key cannot do this right now (403).
        Forbidden => "forbidden",
        /// Not found, or not in this key's domain (404).
        NotFound => "not_found",
        /// The request is understood but not valid (422).
        Validation => "validation",
        /// For example a contact who unsubscribed (409).
        Conflict => "conflict",
        /// Per-minute or warm-up limit (429). Retry later.
        RateLimited => "rate_limited",
        /// Monthly quota used up and no overage (402).
        QuotaExceeded => "quota_exceeded",
        /// Unexpected error (500). Safe to retry.
        Internal => "internal",
    }
}

fn map_is_empty(m: &Map<String, Value>) -> bool {
    m.is_empty()
}

/// A file attached to an [`Email`]. The content is sent in base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Attachment {
    /// File name, for example `invoice-48213.pdf`.
    pub filename: String,
    /// Raw file contents (encoded to base64 when sent).
    #[serde(serialize_with = "base64_bytes")]
    pub content: Vec<u8>,
    /// MIME type. Hermaily guesses it from the file extension when missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// With a Content-ID the file is embedded inline; reference it from the HTML as `cid:<content_id>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
}

fn base64_bytes<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes))
}

impl Attachment {
    /// A regular attachment.
    pub fn new(filename: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Self {
            filename: filename.into(),
            content: content.into(),
            content_type: None,
            content_id: None,
        }
    }

    /// An inline file, referenced from the HTML as `cid:<content_id>`.
    pub fn inline(filename: impl Into<String>, content: impl Into<Vec<u8>>, content_id: impl Into<String>) -> Self {
        Self::new(filename, content).content_id(content_id)
    }

    /// Sets the MIME type.
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }

    /// Sets the Content-ID, which makes the file inline.
    pub fn content_id(mut self, content_id: impl Into<String>) -> Self {
        self.content_id = Some(content_id.into());
        self
    }
}

/// A message for [`Client::send`](crate::Client::send) and [`Client::send_batch`](crate::Client::send_batch)
/// (`SendRequest` in the contract).
///
/// Addresses can be plain (`lucia@example.com`) or with a name (`Lucía <lucia@example.com>`). `to`, `cc` and
/// `bcc` together may have at most 5 distinct addresses on the free plan and 50 on paid plans. Send `html`,
/// `text` or both. Empty fields are left out of the request.
///
/// ```
/// use hermaily::{Attachment, Email};
///
/// let email = Email::new("Acme <hello@acme.example>", "lucia@example.com", "Your order is on its way")
///     .html("<p>Hi Lucía, your order 48213 has shipped.</p>")
///     .text("Hi Lucía, your order 48213 has shipped.")
///     .attachment(Attachment::new("invoice-48213.pdf", b"%PDF-1.7".to_vec()).content_type("application/pdf"))
///     .tag("shipping")
///     .metadata("order_id", "48213");
/// assert_eq!(email.to, ["lucia@example.com"]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Email {
    /// Sender, on a domain verified in your account (the key's domain or a subdomain).
    pub from: String,
    /// Recipients.
    pub to: Vec<String>,
    /// Carbon copy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cc: Vec<String>,
    /// Blind carbon copy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bcc: Vec<String>,
    /// Reply-To. Hermaily uses the first address.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reply_to: Vec<String>,
    /// Subject (not empty).
    pub subject: String,
    /// HTML body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    /// Plain-text body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Extra headers for the message.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Attachments and inline files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// Up to 10 tags, each up to 128 characters, to group and filter messages.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Your own data. It comes back in every webhook for the message, as `message.metadata`.
    #[serde(skip_serializing_if = "map_is_empty")]
    pub metadata: Map<String, Value>,
    /// Sending stream. Defaults to `transactional` (or to the stream the key is restricted to).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
    /// Track opens for this message. Defaults to the sending domain's setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_opens: Option<bool>,
    /// Rewrite links to track clicks. Defaults to the sending domain's setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_clicks: Option<bool>,
}

impl Email {
    /// A message with a sender, a first recipient and a subject. Add a body with [`html`](Self::html) or
    /// [`text`](Self::text).
    pub fn new(from: impl Into<String>, to: impl Into<String>, subject: impl Into<String>) -> Self {
        Self {
            from: from.into(),
            to: vec![to.into()],
            subject: subject.into(),
            ..Self::default()
        }
    }

    /// Adds a recipient.
    pub fn to(mut self, address: impl Into<String>) -> Self {
        self.to.push(address.into());
        self
    }

    /// Adds a Cc recipient.
    pub fn cc(mut self, address: impl Into<String>) -> Self {
        self.cc.push(address.into());
        self
    }

    /// Adds a Bcc recipient.
    pub fn bcc(mut self, address: impl Into<String>) -> Self {
        self.bcc.push(address.into());
        self
    }

    /// Adds a Reply-To address.
    pub fn reply_to(mut self, address: impl Into<String>) -> Self {
        self.reply_to.push(address.into());
        self
    }

    /// Sets the HTML body.
    pub fn html(mut self, html: impl Into<String>) -> Self {
        self.html = Some(html.into());
        self
    }

    /// Sets the plain-text body.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Adds (or replaces) a header.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    /// Adds an attachment or inline file.
    pub fn attachment(mut self, attachment: Attachment) -> Self {
        self.attachments.push(attachment);
        self
    }

    /// Adds a tag.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// Adds (or replaces) a metadata entry. Any JSON value is accepted.
    pub fn metadata(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }

    /// Sets the sending stream.
    pub fn stream(mut self, stream: Stream) -> Self {
        self.stream = Some(stream);
        self
    }

    /// Turns open tracking on or off for this message.
    pub fn track_opens(mut self, on: bool) -> Self {
        self.track_opens = Some(on);
        self
    }

    /// Turns click tracking on or off for this message.
    pub fn track_clicks(mut self, on: bool) -> Self {
        self.track_clicks = Some(on);
        self
    }
}

/// A message accepted by [`Client::send`](crate::Client::send): accepted, not delivered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Accepted {
    /// Message id (UUID), for [`Client::get_message`](crate::Client::get_message) and webhooks.
    pub id: String,
    /// Recipients.
    pub to: Vec<String>,
    /// When it was accepted (RFC 3339).
    pub submitted_at: String,
    /// `queued`, `held` or `suppressed`.
    pub status: AcceptedStatus,
}

/// `error` object of the native API, also used for the failed entries of a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErrorDetail {
    /// Error code.
    pub code: ErrorCode,
    /// Human-readable message, in the client's [`Lang`](crate::Lang).
    pub message: String,
}

impl fmt::Display for ErrorDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (code {})", self.message, self.code)
    }
}

impl std::error::Error for ErrorDetail {}

/// One entry of the batch response: the accepted message or its error.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum BatchEntry {
    Error { error: ErrorDetail },
    Accepted(Accepted),
}

#[derive(Deserialize)]
pub(crate) struct BatchResult {
    pub data: Vec<BatchEntry>,
}

/// A message and its events ([`Client::get_message`](crate::Client::get_message)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Message {
    /// Message id.
    pub id: String,
    /// Sending stream.
    pub stream: Stream,
    /// Sender.
    pub from: String,
    /// Recipients.
    pub to: Vec<String>,
    /// Subject.
    pub subject: String,
    /// Current status.
    pub status: MessageStatus,
    /// Tags, in order (empty if none).
    #[serde(default)]
    pub tags: Vec<String>,
    /// When it was accepted (RFC 3339).
    pub created_at: String,
    /// When it left Hermaily (RFC 3339), if it has.
    #[serde(default)]
    pub sent_at: Option<String>,
    /// Opens recorded.
    pub open_count: i64,
    /// Clicks recorded.
    pub click_count: i64,
    /// Why a `queued` message is still waiting (`daily_limit`), or `None`.
    #[serde(default)]
    pub queue_reason: Option<String>,
    /// Every event recorded, oldest first.
    pub events: Vec<MessageEvent>,
}

/// One event of a [`Message`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MessageEvent {
    /// Event type.
    #[serde(rename = "type")]
    pub event_type: EventType,
    /// Recipient the event refers to, if any.
    #[serde(default)]
    pub recipient: Option<String>,
    /// When it happened (RFC 3339).
    pub occurred_at: String,
    /// Details that depend on the type (`smtp_response`, `diagnostic`, `url`...).
    #[serde(default)]
    pub data: Map<String, Value>,
}

/// The key's domain and whether it can send ([`Client::domain`](crate::Client::domain)).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct KeyDomain {
    /// Domain the key belongs to.
    pub domain: String,
    /// Whether the domain is verified.
    pub verified: bool,
    /// Stream the key is restricted to, or `None` if it can use both.
    pub stream: Option<Stream>,
    /// Account status.
    pub account_status: AccountStatus,
    /// `true` when the domain is verified and the account can send.
    pub can_send: bool,
}

/// A contact with proof of consent, for [`Client::upsert_contact`](crate::Client::upsert_contact)
/// (`ContactRequest` in the contract).
///
/// ```
/// use hermaily::Contact;
///
/// let contact = Contact::new("lucia@example.com", "I want the monthly newsletter")
///     .first_name("Lucía")
///     .consent_source("signup-form");
/// assert_eq!(contact.email, "lucia@example.com");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Contact {
    /// Email address.
    pub email: String,
    /// First name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    /// Last name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    /// Custom fields, usable as variables in campaigns. Values are stored as text.
    #[serde(skip_serializing_if = "map_is_empty")]
    pub attributes: Map<String, Value>,
    /// Lists (UUIDs) to add the contact to.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub list_ids: Vec<String>,
    /// The exact text the person agreed to (proof of consent). Required.
    pub consent_text: String,
    /// IP address from which consent was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_ip: Option<String>,
    /// When consent was given (RFC 3339). Defaults to now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_at: Option<String>,
    /// Where it was collected, for example `signup-form`. Defaults to `api`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_source: Option<String>,
}

impl Contact {
    /// A contact with its address and the text the person agreed to.
    pub fn new(email: impl Into<String>, consent_text: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            consent_text: consent_text.into(),
            ..Self::default()
        }
    }

    /// Sets the first name.
    pub fn first_name(mut self, v: impl Into<String>) -> Self {
        self.first_name = Some(v.into());
        self
    }

    /// Sets the last name.
    pub fn last_name(mut self, v: impl Into<String>) -> Self {
        self.last_name = Some(v.into());
        self
    }

    /// Adds (or replaces) a custom field.
    pub fn attribute(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.attributes.insert(key.into(), value.into());
        self
    }

    /// Adds a list (UUID) to add the contact to.
    pub fn list_id(mut self, id: impl Into<String>) -> Self {
        self.list_ids.push(id.into());
        self
    }

    /// Sets the IP address from which consent was given.
    pub fn consent_ip(mut self, v: impl Into<String>) -> Self {
        self.consent_ip = Some(v.into());
        self
    }

    /// Sets when consent was given (RFC 3339).
    pub fn consent_at(mut self, v: impl Into<String>) -> Self {
        self.consent_at = Some(v.into());
        self
    }

    /// Sets where consent was collected.
    pub fn consent_source(mut self, v: impl Into<String>) -> Self {
        self.consent_source = Some(v.into());
        self
    }
}

/// Answer of [`Client::upsert_contact`](crate::Client::upsert_contact).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ContactCreated {
    /// Contact id.
    pub id: String,
}
