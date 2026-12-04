#![doc = include_str!("../README.md")]
#![warn(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod client;
mod error;
mod types;
pub mod webhook;

// Compila también los ejemplos del README en español (solo con `cargo test`).
#[cfg(doctest)]
#[doc = include_str!("../README.es.md")]
struct ReadmeEs;

pub use client::{Client, ClientBuilder, DEFAULT_BASE_URL, DEFAULT_TIMEOUT, Lang};
pub use error::Error;
pub use types::{
    Accepted, AcceptedStatus, AccountStatus, Attachment, Contact, ContactCreated, Email, ErrorCode, ErrorDetail,
    EventType, KeyDomain, Message, MessageEvent, MessageStatus, Stream,
};

/// Re-export of the `reqwest` version this crate uses, to build a client for
/// [`ClientBuilder::http_client`] without a version mismatch.
pub use reqwest;
