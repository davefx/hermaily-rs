//! Pruebas de la verificación y la lectura de webhooks.
//!
//! Vectores calculados aparte con openssl, igual que firma Hermaily (`sign()` en `src/webhooks_out.rs` del
//! servidor): `printf '%s.%s' "$T" "$BODY" | openssl dgst -sha256 -hmac "$SECRET"`. Son los mismos que usa
//! el paquete de PHP (hermaily-php, `tests/Webhook/WebhookSignatureVerifierTest.php`).

use std::time::Duration;

use hermaily::webhook::{self, EventType, Stream, Webhook, WebhookError};

const T: u64 = 1_763_721_723;
const DELIVERY_SIG: &str = "14afe491d00c29bbc72cd82c46752623c6d7f62417883292558f5d930edea812";
const SECRET: &str = "hmwh_test_secret";

fn body() -> &'static [u8] {
    include_bytes!("fixtures/delivery.json")
}

fn header() -> String {
    format!("t={T},v1={DELIVERY_SIG}")
}

#[test]
fn valid_signature() {
    let wh = Webhook::new(SECRET);
    assert_eq!(wh.verify_at(body(), &header(), T), Ok(()));
    assert_eq!(wh.verify_at(body(), &header(), T + 10), Ok(()));
    assert!(wh.is_valid_at(body(), &header(), T));
}

#[test]
fn vector_from_the_server_rust_test() {
    // Mismo cuerpo y secreto que hermaily_signature_verifiable() en src/webhooks_out.rs del servidor.
    let wh = Webhook::new("secreto");
    let h = "t=1763721723,v1=75986bced284653d47ce611276e19d005be81f565dfaf3bba0382f60b47353a7";
    assert_eq!(wh.verify_at(br#"{"a":1}"#, h, 1_763_721_723), Ok(()));
}

#[test]
fn sign_produces_the_hermaily_header() {
    assert_eq!(Webhook::new(SECRET).sign(body(), T), header());
}

#[test]
fn tolerates_spaces_and_extra_parts() {
    let h = format!(" t={T} , v0=abc , v1={DELIVERY_SIG} ");
    assert_eq!(Webhook::new(SECRET).verify_at(body(), &h, T), Ok(()));
}

#[test]
fn accepts_any_of_several_v1_signatures() {
    let h = format!("t={T},v1={},v1={DELIVERY_SIG}", "0".repeat(64));
    assert_eq!(Webhook::new(SECRET).verify_at(body(), &h, T), Ok(()));
}

#[test]
fn malformed_headers() {
    let sig = format!("v1={DELIVERY_SIG}");
    let cases = [
        String::new(),
        sig.clone(),
        format!("t={T}"),
        format!("t=abc,{sig}"),
        format!("t=-5,{sig}"),
        format!("t=,{sig}"),
        format!("t={T},v1="),
    ];
    let wh = Webhook::new(SECRET);
    for h in cases {
        assert_eq!(
            wh.verify_at(body(), &h, T),
            Err(WebhookError::MalformedSignature),
            "header {h:?}"
        );
        assert!(!wh.is_valid_at(body(), &h, T));
    }
}

#[test]
fn signatures_that_do_not_match() {
    let cases = [
        format!("t={T},v1={}", "0".repeat(64)),
        format!("t={T},v1={}", DELIVERY_SIG.to_uppercase()),
        format!("t={},v1={DELIVERY_SIG}", T + 1),
        format!("t={T},v1={}", &DELIVERY_SIG[..63]),
    ];
    let wh = Webhook::new(SECRET);
    for h in cases {
        assert_eq!(
            wh.verify_at(body(), &h, T),
            Err(WebhookError::SignatureMismatch),
            "header {h:?}"
        );
    }
}

#[test]
fn tampered_body() {
    let tampered = String::from_utf8(body().to_vec())
        .unwrap()
        .replace("delivery", "bounce");
    assert_eq!(
        Webhook::new(SECRET).verify_at(tampered.as_bytes(), &header(), T),
        Err(WebhookError::SignatureMismatch)
    );
}

#[test]
fn wrong_secret() {
    assert_eq!(
        Webhook::new("hmwh_other").verify_at(body(), &header(), T),
        Err(WebhookError::SignatureMismatch)
    );
}

#[test]
fn empty_secret_never_verifies() {
    assert_eq!(
        Webhook::new("").verify_at(body(), &header(), T),
        Err(WebhookError::EmptySecret)
    );
}

#[test]
fn timestamp_tolerance() {
    let wh = Webhook::new(SECRET);
    assert!(wh.is_valid_at(body(), &header(), T + 300));
    assert!(wh.is_valid_at(body(), &header(), T - 300));
    assert_eq!(wh.verify_at(body(), &header(), T + 301), Err(WebhookError::Expired));
    assert_eq!(wh.verify_at(body(), &header(), T - 301), Err(WebhookError::Expired));
    assert_eq!(wh.verify_at(body(), &header(), T + 3600), Err(WebhookError::Expired));
}

#[test]
fn expired_is_checked_before_the_signature() {
    // Como en PHP: una firma vieja se rechaza por la ventana aunque además no coincida.
    let h = format!("t={T},v1={}", "0".repeat(64));
    assert_eq!(
        Webhook::new(SECRET).verify_at(body(), &h, T + 3600),
        Err(WebhookError::Expired)
    );
}

#[test]
fn custom_and_disabled_tolerance() {
    let short = Webhook::new(SECRET).tolerance(Duration::from_secs(10));
    assert_eq!(short.verify_at(body(), &header(), T + 11), Err(WebhookError::Expired));
    let off = Webhook::new(SECRET).tolerance(Duration::ZERO);
    assert_eq!(off.verify_at(body(), &header(), T + 86_400 * 365), Ok(()));
}

#[test]
fn uses_the_current_time_by_default() {
    let wh = Webhook::new(SECRET);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert_eq!(wh.verify(b"{}", &wh.sign(b"{}", now)), Ok(()));
    assert_eq!(
        wh.verify(b"{}", &wh.sign(b"{}", now - 3600)),
        Err(WebhookError::Expired)
    );
}

#[test]
fn free_function_verify() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let h = Webhook::new(SECRET).sign(body(), now);
    assert_eq!(webhook::verify(body(), &h, SECRET, webhook::DEFAULT_TOLERANCE), Ok(()));
    assert_eq!(
        webhook::verify(body(), &h, "other", webhook::DEFAULT_TOLERANCE),
        Err(WebhookError::SignatureMismatch)
    );
}

#[test]
fn verify_from_a_header_map() {
    let wh = Webhook::new(SECRET).tolerance(Duration::ZERO);
    let mut headers = http::HeaderMap::new();
    assert_eq!(
        wh.verify_headers(body(), &headers),
        Err(WebhookError::MalformedSignature)
    );
    headers.insert("x-hermaily-signature", header().parse().unwrap());
    assert_eq!(wh.verify_headers(body(), &headers), Ok(()));
    assert_eq!(webhook::SIGNATURE_HEADER, "X-Hermaily-Signature");
}

#[test]
fn parses_the_documented_delivery_example() {
    let ev = webhook::parse(body()).unwrap();
    assert_eq!(ev.id, "91342");
    assert_eq!(ev.event_type, EventType::Delivery);
    assert_eq!(ev.occurred_at, "2026-11-21T10:42:03.120Z");
    assert_eq!(ev.recipient.as_deref(), Some("lucia@example.com"));
    assert_eq!(ev.data["smtp_response"], "250 2.0.0 OK");
    assert_eq!(ev.data["processing_ms"], 1840);
    assert_eq!(ev.data["permanent"], false);

    let m = &ev.message;
    assert_eq!(m.id, "0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11");
    assert_eq!(m.from, "Acme <hello@acme.example>");
    assert_eq!(m.to, vec!["lucia@example.com"]);
    assert_eq!(m.subject, "Your order is on its way");
    // La carga de ejemplo solo trae la etiqueta obsoleta `tag`: pasa a `tags`.
    assert_eq!(m.tags, vec!["shipping"]);
    assert_eq!(m.metadata["order_id"], "48213");
    assert_eq!(m.stream, Some(Stream::Transactional));
}

#[test]
fn tags_win_over_the_deprecated_tag() {
    let ev = webhook::parse(
        br#"{"id":"1","type":"click","occurred_at":"2026-11-21T10:42:03Z","message":{"tags":["a","b"],"tag":"a"},"data":{"url":"https://x.example"}}"#,
    )
    .unwrap();
    assert_eq!(ev.message.tags, vec!["a", "b"]);
    assert_eq!(ev.event_type, EventType::Click);
}

#[test]
fn every_contract_event_type() {
    let all = [
        ("send", EventType::Send),
        ("delivery", EventType::Delivery),
        ("delivery_delay", EventType::DeliveryDelay),
        ("bounce", EventType::Bounce),
        ("complaint", EventType::Complaint),
        ("reject", EventType::Reject),
        ("open", EventType::Open),
        ("click", EventType::Click),
        ("rendering_failure", EventType::RenderingFailure),
        ("unsubscribe", EventType::Unsubscribe),
    ];
    for (name, expected) in all {
        let payload = format!(
            r#"{{"id":"1","type":"{name}","occurred_at":"2026-11-21T10:42:03.120Z","message":{{}},"recipient":null,"data":{{}}}}"#
        );
        let ev = webhook::parse(payload.as_bytes()).unwrap();
        assert_eq!(ev.event_type, expected);
        assert_eq!(ev.event_type.as_str(), name);
        assert_eq!(ev.recipient, None);
        assert_eq!(ev.message.id, "");
        assert!(ev.message.tags.is_empty());
        assert!(ev.message.metadata.is_empty());
        assert_eq!(ev.message.stream, None);
    }
}

#[test]
fn unknown_type_is_kept() {
    let ev = webhook::parse(
        br#"{"id":"1","type":"something_new","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#,
    )
    .unwrap();
    assert_eq!(ev.event_type, EventType::Other("something_new".into()));
    assert_eq!(ev.event_type.as_str(), "something_new");
}

#[test]
fn message_and_data_may_be_missing() {
    let ev = webhook::parse(br#"{"id":"1","type":"open","occurred_at":"2026-11-21T10:42:03Z"}"#).unwrap();
    assert!(ev.data.is_empty());
    assert_eq!(ev.message.subject, "");
}

#[test]
fn invalid_payloads() {
    let cases: [&[u8]; 6] = [
        b"nope",
        b"[1,2]",
        br#"{"type":"delivery","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#,
        br#"{"id":"1","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#,
        br#"{"id":"1","type":"delivery","message":{},"data":{}}"#,
        br#"{"id":"1","type":"delivery","occurred_at":"2026-11-21T10:42:03Z","message":[],"data":{}}"#,
    ];
    for p in cases {
        assert!(
            matches!(webhook::parse(p), Err(WebhookError::InvalidPayload(_))),
            "{}",
            String::from_utf8_lossy(p)
        );
    }
}

#[test]
fn verify_and_parse() {
    let wh = Webhook::new(SECRET);
    let ev = wh.verify_and_parse_at(body(), &header(), T).unwrap();
    assert_eq!(ev.id, "91342");
    assert_eq!(
        wh.verify_and_parse_at(b"{}", &header(), T).unwrap_err(),
        WebhookError::SignatureMismatch
    );
    // Firma válida de un cuerpo que no es un evento.
    assert!(matches!(
        wh.verify_and_parse_at(b"[]", &wh.sign(b"[]", T), T),
        Err(WebhookError::InvalidPayload(_))
    ));
}

#[test]
fn errors_are_std_errors_with_messages() {
    let e: Box<dyn std::error::Error> = Box::new(WebhookError::Expired);
    assert!(e.to_string().contains("tolerance"));
    assert!(
        WebhookError::MalformedSignature
            .to_string()
            .contains("X-Hermaily-Signature")
    );
    assert!(WebhookError::SignatureMismatch.to_string().contains("does not match"));
}

#[test]
fn debug_does_not_leak_the_secret() {
    let wh = Webhook::new("hmwh_super_secret_value");
    assert!(!format!("{wh:?}").contains("super_secret"));
}
