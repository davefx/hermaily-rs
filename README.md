# Hermaily for Rust

Official Rust client for [Hermaily](https://hermaily.com), transactional and broadcast email hosted in the
European Union.

- An async client for the native API (`https://api.hermaily.com/v1`): send one message or a batch of up to 500,
  follow a message and its events, check the key's domain and add contacts with proof of consent.
- A verifier and parser for Hermaily webhooks (`X-Hermaily-Signature`, HMAC-SHA256, constant-time comparison).
- HTTPS with rustls: no OpenSSL.

[Leer en español](https://github.com/davefx/hermaily-rs/blob/main/README.es.md)

## Requirements

- Rust 1.85 or later, and an async runtime (the examples use Tokio)
- A Hermaily API key (`hm_...`) for a verified domain: <https://app.hermaily.com/api-keys>

## Install

```bash
cargo add hermaily
cargo add tokio --features macros,rt-multi-thread
```

## Send an email

```rust,no_run
use hermaily::{Attachment, Client, Email};

#[tokio::main]
async fn main() -> Result<(), hermaily::Error> {
    let client = Client::new(std::env::var("HERMAILY_API_KEY").expect("HERMAILY_API_KEY"));

    let email = Email::new("Acme <hello@acme.example>", "lucia@example.com", "Your order is on its way")
        .html("<p>Hi Lucía, your order 48213 has shipped.</p>")
        .text("Hi Lucía, your order 48213 has shipped.")
        .attachment(Attachment::new("invoice-48213.pdf", std::fs::read("invoice-48213.pdf").unwrap()))
        .tag("shipping")
        .metadata("order_id", "48213");

    let accepted = client.send(&email).await?;
    println!("{} is {}", accepted.id, accepted.status); // "queued", "held" or "suppressed"
    Ok(())
}
```

A successful `send` means accepted, not delivered. If every recipient is on the suppression list, Hermaily still
accepts the message (status `suppressed`) and nothing is sent; follow messages with `get_message` or with webhooks.

`Email` has a builder method for every field of the API's `SendRequest`:

| Method | Field |
| --- | --- |
| `Email::new(from, to, subject)`, `.to(..)`, `.cc(..)`, `.bcc(..)`, `.reply_to(..)` | `from`, `to`, `cc`, `bcc`, `reply_to` (`Name <email>` is accepted) |
| `.html(..)`, `.text(..)` | `html`, `text` (send one or both) |
| `.attachment(Attachment::new(name, bytes))`, `Attachment::inline(name, bytes, cid)` | `attachments[]` (base64 is done for you; inline files are referenced as `cid:...`) |
| `.header(name, value)` | `headers` |
| `.tag(..)` | `tags` (up to 10) |
| `.metadata(key, value)` | `metadata` (comes back in every webhook) |
| `.stream(Stream::Broadcast)` | `stream` (one recipient per message, paid plans) |
| `.track_opens(bool)`, `.track_clicks(bool)` | `track_opens`, `track_clicks` |

## Configuration

```rust,no_run
use std::time::Duration;
use hermaily::{Client, Lang};

# fn main() -> Result<(), hermaily::Error> {
let client = Client::builder("hm_...")
    .lang(Lang::Es)                          // error messages in Spanish (default: English)
    .timeout(Duration::from_secs(10))        // per request (default: 30 s)
    .base_url("https://api.hermaily.com")    // the default
    // .http_client(my_reqwest_client)       // your own reqwest::Client (proxy, TLS backend...)
    .build()?;
# Ok(()) }
```

The crate re-exports the `reqwest` it uses (`hermaily::reqwest`), so a custom client always has the right version.
The default `rustls` feature gives HTTPS through rustls. With `default-features = false`, pass a `reqwest::Client`
built with the TLS backend you prefer.

## Other operations

```rust,no_run
use hermaily::{Client, Contact, Email};

# async fn run(client: Client) -> Result<(), hermaily::Error> {
// Up to 500 messages; each one is accepted or rejected on its own, in order.
let emails = vec![
    Email::new("hello@acme.example", "ana@example.com", "Welcome").text("Hi Ana"),
    Email::new("hello@acme.example", "luis@example.com", "Welcome").text("Hi Luis"),
];
for result in client.send_batch(&emails).await? {
    match result {
        Ok(accepted) => println!("accepted {}", accepted.id),
        Err(e) => eprintln!("rejected: {} ({})", e.message, e.code),
    }
}

// A message and its events, oldest first.
let message = client.get_message("0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11").await?;
println!("{}: {} events", message.status, message.events.len());

// The key's domain and whether it can send.
let domain = client.domain().await?;
println!("{} verified={} can_send={}", domain.domain, domain.verified, domain.can_send);

// Add or update a contact with proof of consent.
let contact = Contact::new("lucia@example.com", "I want the monthly newsletter")
    .first_name("Lucía")
    .list_id("5f0c2b1e-8a7d-4c1e-9b0a-1d2e3f4a5b6c")
    .consent_source("signup-form");
client.upsert_contact(&contact).await?;
# Ok(()) }
```

## Errors

Every call returns `Result<_, hermaily::Error>`:

- `Error::Api { status, code, message, request_id }`: the API answered with an error. `code` is one of
  `unauthorized`, `forbidden`, `not_found`, `validation`, `conflict`, `rate_limited`, `quota_exceeded`,
  `internal` (`ErrorCode`), and `message` is in the client's language. A body the server could not parse is
  rejected with a plain-text explanation: then `code` is `None` and `message` is that text. `request_id` is the
  `x-request-id` header, useful when you contact support.
- `Error::Http`: connection, TLS or timeout errors (from reqwest).
- `Error::Decode`: a successful answer that does not match the API contract.
- `Error::Config`: an invalid base URL.

`rate_limited` and `internal` are safe to retry later; Hermaily sends no `Retry-After` header.

```rust,no_run
use hermaily::{Client, Email, Error, ErrorCode};

# async fn run(client: Client, email: Email) {
match client.send(&email).await {
    Ok(accepted) => println!("queued {}", accepted.id),
    Err(Error::Api { code: Some(ErrorCode::RateLimited), .. }) => { /* retry later */ }
    Err(e) => eprintln!("{e}"), // "Invalid API key (code unauthorized, HTTP 401)"
}
# }
```

## Webhooks

Hermaily signs every webhook with `X-Hermaily-Signature: t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>." + body)>`.
`Webhook` checks it over the raw body in constant time and rejects signatures older than 5 minutes (configurable;
`Duration::ZERO` disables the check). Every webhook format carries this header, so the verifier works whichever
format you chose in the dashboard. `webhook::parse` reads the native format into a `WebhookEvent`.

```rust
use hermaily::webhook::{EventType, Webhook, WebhookError};

fn handle(raw_body: &[u8], signature_header: &str) -> u16 {
    let webhook = Webhook::new("hmwh_your_secret"); // usually from an environment variable
    let event = match webhook.verify_and_parse(raw_body, signature_header) {
        Ok(event) => event,
        Err(WebhookError::InvalidPayload(_)) => return 400,
        Err(_) => return 401, // missing, malformed, expired or wrong signature
    };
    if event.event_type == EventType::Bounce {
        // event.recipient, event.data["diagnostic"], event.message.metadata["order_id"] ...
    }
    204
}
# let body = br#"{"id":"1","type":"bounce","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#;
# let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
# assert_eq!(handle(body, &Webhook::new("hmwh_your_secret").sign(body, now)), 204);
```

With axum, hyper or anything else built on the `http` crate, take the body as raw bytes and pass the headers:

```rust
use hermaily::webhook::{self, Webhook};

// In axum: async fn hook(headers: HeaderMap, body: Bytes) -> StatusCode { handle(&headers, &body) }
fn handle(headers: &http::HeaderMap, body: &[u8]) -> http::StatusCode {
    let webhook = Webhook::new(std::env::var("HERMAILY_WEBHOOK_SECRET").unwrap_or_default());
    if webhook.verify_headers(body, headers).is_err() {
        return http::StatusCode::UNAUTHORIZED;
    }
    let Ok(event) = webhook::parse(body) else {
        return http::StatusCode::BAD_REQUEST;
    };
    println!("{} {}", event.id, event.event_type);
    http::StatusCode::NO_CONTENT
}
# assert_eq!(handle(&http::HeaderMap::new(), b"{}"), http::StatusCode::UNAUTHORIZED);
```

Event types: `send`, `delivery`, `delivery_delay`, `bounce`, `complaint`, `reject`, `open`, `click`,
`rendering_failure`, `unsubscribe`; a type this version does not know yet arrives as `EventType::Other`. Delivery is
at least once: use `event.id` to discard duplicates. To test your endpoint, `webhook.sign(body, timestamp)` returns
the header Hermaily would send.

## SMTP with lettre

Hermaily's API takes structured messages, not raw MIME, so this crate has no adapter for lettre's `Message`. If
your application already builds messages with [lettre](https://crates.io/crates/lettre), send them through the
SMTP relay instead: `smtp.hermaily.com`, port 587 with STARTTLS (or 465 with implicit TLS), user `apikey`, password
your API key.

```toml
lettre = { version = "0.11", default-features = false, features = ["builder", "smtp-transport", "tokio1", "tokio1-rustls", "aws-lc-rs", "webpki-roots", "hostname"] }
```

```rust,no_run
use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut email = Message::builder()
        .from("Acme <hello@acme.example>".parse()?)
        .to("Lucía <lucia@example.com>".parse()?)
        .subject("Your order is on its way")
        .header(ContentType::TEXT_PLAIN)
        .body(String::from("Hi Lucía, your order 48213 has shipped."))?;
    // Optional: a tag (repeat the header for several) and the broadcast stream.
    email.headers_mut().insert_raw(HeaderValue::new(
        HeaderName::new_from_ascii_str("X-Hermaily-Tag"),
        "shipping".to_string(),
    ));

    let mailer = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay("smtp.hermaily.com")?
        .port(587)
        .credentials(Credentials::new("apikey".to_string(), std::env::var("HERMAILY_API_KEY")?))
        .build();
    mailer.send(email).await?;
    Ok(())
}
```

Over SMTP, `X-Hermaily-Tag` sets a tag and `X-Hermaily-Stream: broadcast` selects the broadcast stream. The relay
has no metadata field and does not rewrite links (no click tracking); use the API for those.

## Development

```bash
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

The tests use a mock HTTP server (wiremock) and webhook vectors computed with openssl exactly as the Hermaily server
signs. They need no network or API key.

## License

MIT. See [LICENSE](https://github.com/davefx/hermaily-rs/blob/main/LICENSE).
