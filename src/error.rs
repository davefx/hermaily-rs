//! Errores del cliente.

use crate::types::ErrorCode;

/// Error of a [`Client`](crate::Client) call.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The API answered with an error status.
    ///
    /// For the native error object (`{"error": {"code", "message"}}`), `code` and `message` come from it and
    /// `message` is in the client's [`Lang`](crate::Lang). Bodies the server could not parse are rejected with
    /// `400`, `415` or `422` and a plain-text explanation: then `code` is `None` and `message` is that text.
    #[error("{message} (code {}, HTTP {status})", code.as_ref().map_or("none", |c| c.as_str()))]
    Api {
        /// HTTP status.
        status: u16,
        /// Error code, when the body was the native error object.
        code: Option<ErrorCode>,
        /// Human-readable message.
        message: String,
        /// Value of the `x-request-id` response header, useful when contacting support.
        request_id: Option<String>,
    },
    /// The request could not be sent or the response could not be read (connection, TLS, timeout...).
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    /// A successful answer whose body does not match the contract.
    #[error("could not decode the Hermaily response (HTTP {status}): {source}")]
    Decode {
        /// HTTP status.
        status: u16,
        /// The JSON error.
        source: serde_json::Error,
    },
    /// Invalid client configuration (for example, a base URL that is not http or https).
    #[error("invalid configuration: {0}")]
    Config(String),
}

impl Error {
    /// The HTTP status of an [`Error::Api`] or [`Error::Decode`].
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } | Self::Decode { status, .. } => Some(*status),
            Self::Http(e) => e.status().map(|s| s.as_u16()),
            Self::Config(_) => None,
        }
    }

    /// The error code of an [`Error::Api`] with the native error object.
    pub fn code(&self) -> Option<&ErrorCode> {
        match self {
            Self::Api { code, .. } => code.as_ref(),
            _ => None,
        }
    }
}
