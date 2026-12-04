# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-04

### Added

- Async `Client` for the native API, with a builder for the API key, base URL, language of error messages
  (`Lang::En` or `Lang::Es`, sent as `Accept-Language`), per-request timeout and a custom `reqwest::Client`.
  HTTPS through rustls by default (feature `rustls`), no OpenSSL.
- `send` (`POST /v1/send`), `send_batch` (`POST /v1/send/batch`, one result per message), `get_message`
  (`GET /v1/messages/{id}` with its events), `domain` (`GET /v1/domain`) and `upsert_contact`
  (`POST /v1/contacts`).
- `Email` builder with from, to, cc, bcc, reply-to, subject, text, HTML, attachments and inline files (`content_id`),
  headers, tags, metadata, stream and open/click tracking; `Contact` builder with proof of consent.
- `Error` with `Api { status, code, message, request_id }`, `Http`, `Decode` and `Config`; plain-text rejections
  keep their text.
- `webhook` module: `Webhook` verifier for `X-Hermaily-Signature` (HMAC-SHA256, constant-time comparison,
  timestamp tolerance of 5 minutes by default, `verify_headers` for `http::HeaderMap`, `sign` for tests), the
  `webhook::verify` shorthand, and `webhook::parse` into a typed `WebhookEvent` with `EventType`.
- Documentation for sending with lettre through the SMTP relay.

[0.1.0]: https://github.com/davefx/hermaily-rs/releases/tag/v0.1.0
