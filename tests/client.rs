//! Pruebas del cliente contra un servidor simulado (wiremock): forma de cada petición, decodificación de las
//! respuestas del contrato (docs/openapi.yaml del servidor) y traducción de los errores.

use std::time::Duration;

use hermaily::{
    AcceptedStatus, AccountStatus, Attachment, Client, Contact, Email, Error, ErrorCode, EventType, Lang,
    MessageStatus, Stream,
};
use serde_json::{Value, json};
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const KEY: &str = "hm_test_key";

fn client(server: &MockServer) -> Client {
    Client::builder(KEY).base_url(server.uri()).build().unwrap()
}

fn accepted() -> Value {
    json!({
        "id": "0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11",
        "to": ["lucia@example.com"],
        "submitted_at": "2026-11-21T10:42:01.000Z",
        "status": "queued"
    })
}

#[tokio::test]
async fn send_posts_the_native_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/send"))
        .and(header("authorization", "Bearer hm_test_key"))
        .and(header("accept-language", "en"))
        .and(header("accept", "application/json"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "from": "Acme <hello@acme.example>",
            "to": ["lucia@example.com", "ana@example.com"],
            "cc": ["cc@example.com"],
            "bcc": ["bcc@example.com"],
            "reply_to": ["support@acme.example"],
            "subject": "Your order is on its way",
            "html": "<p>Hi Lucía, your order 48213 has shipped.</p><img src=\"cid:logo\">",
            "text": "Hi Lucía, your order 48213 has shipped.",
            "headers": {"X-Entity-Ref-ID": "48213"},
            "attachments": [
                {"filename": "invoice-48213.pdf", "content": "JVBERi0=", "content_type": "application/pdf"},
                {"filename": "logo.png", "content": "iVBORw==", "content_id": "logo"}
            ],
            "tags": ["shipping", "es"],
            "metadata": {"order_id": "48213", "attempt": 2},
            "stream": "transactional",
            "track_opens": true,
            "track_clicks": false
        })))
        .respond_with(ResponseTemplate::new(202).set_body_json(accepted()))
        .expect(1)
        .mount(&server)
        .await;

    let email = Email::new(
        "Acme <hello@acme.example>",
        "lucia@example.com",
        "Your order is on its way",
    )
    .to("ana@example.com")
    .cc("cc@example.com")
    .bcc("bcc@example.com")
    .reply_to("support@acme.example")
    .html("<p>Hi Lucía, your order 48213 has shipped.</p><img src=\"cid:logo\">")
    .text("Hi Lucía, your order 48213 has shipped.")
    .header("X-Entity-Ref-ID", "48213")
    .attachment(Attachment::new("invoice-48213.pdf", b"%PDF-".to_vec()).content_type("application/pdf"))
    .attachment(Attachment::inline("logo.png", vec![0x89, b'P', b'N', b'G'], "logo"))
    .tag("shipping")
    .tag("es")
    .metadata("order_id", "48213")
    .metadata("attempt", 2)
    .stream(Stream::Transactional)
    .track_opens(true)
    .track_clicks(false);

    let acc = client(&server).send(&email).await.unwrap();
    assert_eq!(acc.id, "0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11");
    assert_eq!(acc.to, vec!["lucia@example.com"]);
    assert_eq!(acc.submitted_at, "2026-11-21T10:42:01.000Z");
    assert_eq!(acc.status, AcceptedStatus::Queued);
}

#[tokio::test]
async fn minimal_email_leaves_out_empty_fields() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/send"))
        .and(body_json(
            json!({"from": "hello@acme.example", "to": ["lucia@example.com"], "subject": "Hi", "text": "Hello"}),
        ))
        .respond_with(ResponseTemplate::new(202).set_body_json(accepted()))
        .expect(1)
        .mount(&server)
        .await;

    let email = Email::new("hello@acme.example", "lucia@example.com", "Hi").text("Hello");
    client(&server).send(&email).await.unwrap();
}

#[tokio::test]
async fn spanish_error_messages_and_custom_user_agent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/domain"))
        .and(header("accept-language", "es"))
        .respond_with(|req: &Request| {
            let ua = req.headers.get("user-agent").unwrap().to_str().unwrap().to_string();
            assert!(ua.starts_with("hermaily-rs/"), "{ua}");
            ResponseTemplate::new(200).set_body_json(json!({
                "domain": "acme.example", "verified": true, "stream": null, "account_status": "active", "can_send": true
            }))
        })
        .expect(1)
        .mount(&server)
        .await;

    let c = Client::builder(KEY)
        .base_url(server.uri())
        .lang(Lang::Es)
        .build()
        .unwrap();
    let d = c.domain().await.unwrap();
    assert_eq!(d.domain, "acme.example");
    assert!(d.verified);
    assert_eq!(d.stream, None);
    assert_eq!(d.account_status, AccountStatus::Active);
    assert!(d.can_send);
}

#[tokio::test]
async fn domain_restricted_to_a_stream() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/domain"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "domain": "acme.example", "verified": false, "stream": "broadcast", "account_status": "pending", "can_send": false
        })))
        .mount(&server)
        .await;
    let d = client(&server).domain().await.unwrap();
    assert_eq!(d.stream, Some(Stream::Broadcast));
    assert_eq!(d.account_status, AccountStatus::Pending);
}

#[tokio::test]
async fn send_batch_mixes_accepted_and_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/send/batch"))
        .and(header("authorization", "Bearer hm_test_key"))
        .and(body_json(json!([
            {"from": "a@acme.example", "to": ["x@example.com"], "subject": "One", "text": "1"},
            {"from": "a@other.example", "to": ["y@example.com"], "subject": "Two", "html": "<p>2</p>"}
        ])))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [
            accepted(),
            {"error": {"code": "validation", "message": "The sender's domain (other.example) is not verified in this account"}}
        ]})))
        .expect(1)
        .mount(&server)
        .await;

    let emails = vec![
        Email::new("a@acme.example", "x@example.com", "One").text("1"),
        Email::new("a@other.example", "y@example.com", "Two").html("<p>2</p>"),
    ];
    let out = client(&server).send_batch(&emails).await.unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].as_ref().unwrap().status, AcceptedStatus::Queued);
    let err = out[1].as_ref().unwrap_err();
    assert_eq!(err.code, ErrorCode::Validation);
    assert!(err.message.contains("not verified"));
}

#[tokio::test]
async fn get_message_with_events() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/messages/0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11"))
        .and(header("authorization", "Bearer hm_test_key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11",
            "stream": "transactional",
            "from": "Acme <hello@acme.example>",
            "to": ["lucia@example.com"],
            "subject": "Your order is on its way",
            "status": "delivered",
            "tag": "shipping",
            "tags": ["shipping", "es"],
            "created_at": "2026-11-21T10:42:01Z",
            "sent_at": "2026-11-21T10:42:02Z",
            "open_count": 1,
            "click_count": 0,
            "queue_reason": null,
            "events": [
                {"type": "send", "recipient": "lucia@example.com", "occurred_at": "2026-11-21T10:42:02Z", "data": {}},
                {"type": "delivery", "recipient": "lucia@example.com", "occurred_at": "2026-11-21T10:42:03Z",
                 "data": {"smtp_response": "250 2.0.0 OK"}},
                {"type": "brand_new", "recipient": null, "occurred_at": "2026-11-21T10:43:00Z", "data": {}}
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let m = client(&server)
        .get_message("0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11")
        .await
        .unwrap();
    assert_eq!(m.status, MessageStatus::Delivered);
    assert_eq!(m.stream, Stream::Transactional);
    assert_eq!(m.tags, vec!["shipping", "es"]);
    assert_eq!(m.sent_at.as_deref(), Some("2026-11-21T10:42:02Z"));
    assert_eq!(m.open_count, 1);
    assert_eq!(m.queue_reason, None);
    assert_eq!(m.events.len(), 3);
    assert_eq!(m.events[1].event_type, EventType::Delivery);
    assert_eq!(m.events[1].data["smtp_response"], "250 2.0.0 OK");
    assert_eq!(m.events[2].event_type, EventType::Other("brand_new".into()));
    assert_eq!(m.events[2].recipient, None);
}

#[tokio::test]
async fn message_id_is_a_single_escaped_path_segment() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/messages/a%2Fb%3Fc"))
        .respond_with(
            ResponseTemplate::new(404).set_body_json(json!({"error": {"code": "not_found", "message": "Not found"}})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let err = client(&server).get_message("a/b?c").await.unwrap_err();
    assert_eq!(err.code(), Some(&ErrorCode::NotFound));
    assert_eq!(err.status(), Some(404));
}

#[tokio::test]
async fn upsert_contact() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/contacts"))
        .and(header("authorization", "Bearer hm_test_key"))
        .and(body_json(json!({
            "email": "lucia@example.com",
            "first_name": "Lucía",
            "last_name": "Pérez",
            "attributes": {"plan": "pro"},
            "list_ids": ["5f0c2b1e-8a7d-4c1e-9b0a-1d2e3f4a5b6c"],
            "consent_text": "I want the monthly newsletter",
            "consent_ip": "203.0.113.7",
            "consent_at": "2026-11-21T10:00:00Z",
            "consent_source": "signup-form"
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id": "9a8b7c6d-0000-4000-8000-000000000001"})))
        .expect(1)
        .mount(&server)
        .await;

    let contact = Contact::new("lucia@example.com", "I want the monthly newsletter")
        .first_name("Lucía")
        .last_name("Pérez")
        .attribute("plan", "pro")
        .list_id("5f0c2b1e-8a7d-4c1e-9b0a-1d2e3f4a5b6c")
        .consent_ip("203.0.113.7")
        .consent_at("2026-11-21T10:00:00Z")
        .consent_source("signup-form");
    let created = client(&server).upsert_contact(&contact).await.unwrap();
    assert_eq!(created.id, "9a8b7c6d-0000-4000-8000-000000000001");
}

#[tokio::test]
async fn minimal_contact() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/contacts"))
        .and(body_json(json!({"email": "a@example.com", "consent_text": "Yes"})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id": "x"})))
        .expect(1)
        .mount(&server)
        .await;
    client(&server)
        .upsert_contact(&Contact::new("a@example.com", "Yes"))
        .await
        .unwrap();
}

#[tokio::test]
async fn api_errors_are_mapped() {
    let cases = [
        (401, "unauthorized", ErrorCode::Unauthorized),
        (402, "quota_exceeded", ErrorCode::QuotaExceeded),
        (403, "forbidden", ErrorCode::Forbidden),
        (404, "not_found", ErrorCode::NotFound),
        (409, "conflict", ErrorCode::Conflict),
        (422, "validation", ErrorCode::Validation),
        (429, "rate_limited", ErrorCode::RateLimited),
        (500, "internal", ErrorCode::Internal),
        (418, "teapot", ErrorCode::Other("teapot".into())),
    ];
    for (status, code, expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/send"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("x-request-id", "req-123")
                    .set_body_json(json!({"error": {"code": code, "message": format!("message {code}")}})),
            )
            .mount(&server)
            .await;
        let err = client(&server)
            .send(&Email::new("a@acme.example", "b@example.com", "S").text("t"))
            .await
            .unwrap_err();
        match &err {
            Error::Api {
                status: s,
                code: c,
                message,
                request_id,
            } => {
                assert_eq!(*s, status);
                assert_eq!(c.as_ref(), Some(&expected));
                assert_eq!(message, &format!("message {code}"));
                assert_eq!(request_id.as_deref(), Some("req-123"));
            }
            other => panic!("unexpected {other:?}"),
        }
        let shown = err.to_string();
        assert!(
            shown.contains(&format!("message {code}")) && shown.contains(&status.to_string()),
            "{shown}"
        );
    }
}

#[tokio::test]
async fn plain_text_rejections_keep_the_body() {
    // Cuerpos que no se pueden leer: el servidor contesta texto plano, no el objeto de error.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/send"))
        .respond_with(
            ResponseTemplate::new(422).set_body_string("Failed to deserialize the JSON body: missing field `to`\n"),
        )
        .mount(&server)
        .await;
    let err = client(&server)
        .send(&Email::new("a@acme.example", "b@example.com", "S"))
        .await
        .unwrap_err();
    match err {
        Error::Api {
            status,
            code,
            message,
            request_id,
        } => {
            assert_eq!(status, 422);
            assert_eq!(code, None);
            assert_eq!(message, "Failed to deserialize the JSON body: missing field `to`");
            assert_eq!(request_id, None);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn unexpected_success_bodies_are_decode_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/send"))
        .respond_with(ResponseTemplate::new(202).set_body_string("not json"))
        .mount(&server)
        .await;
    let err = client(&server)
        .send(&Email::new("a@acme.example", "b@example.com", "S").text("t"))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { status: 202, .. }), "{err:?}");
}

#[tokio::test]
async fn timeouts_are_http_errors() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/domain"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(500)))
        .mount(&server)
        .await;
    let c = Client::builder(KEY)
        .base_url(server.uri())
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    let err = c.domain().await.unwrap_err();
    match err {
        Error::Http(e) => assert!(e.is_timeout()),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn custom_reqwest_client_and_base_url_with_path() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/proxy/v1/domain"))
        .and(header("x-extra", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "domain": "acme.example", "verified": true, "stream": "transactional", "account_status": "active", "can_send": true
        })))
        .expect(1)
        .mount(&server)
        .await;
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("x-extra", "1".parse().unwrap());
    let http = reqwest::Client::builder().default_headers(headers).build().unwrap();
    let c = Client::builder(KEY)
        .base_url(format!("{}/proxy/", server.uri()))
        .http_client(http)
        .build()
        .unwrap();
    assert_eq!(c.domain().await.unwrap().stream, Some(Stream::Transactional));
}

#[test]
fn invalid_base_url_is_rejected() {
    let err = Client::builder(KEY).base_url("not a url").build().unwrap_err();
    assert!(matches!(err, Error::Config(_)), "{err:?}");
    let err = Client::builder(KEY).base_url("ftp://x.example").build().unwrap_err();
    assert!(matches!(err, Error::Config(_)), "{err:?}");
}

#[test]
fn defaults() {
    let c = Client::new(KEY);
    assert_eq!(c.base_url().as_str(), "https://api.hermaily.com/");
    assert_eq!(c.lang(), Lang::En);
    assert_eq!(hermaily::DEFAULT_BASE_URL, "https://api.hermaily.com");
}

#[test]
fn debug_does_not_leak_the_api_key() {
    let c = Client::new("hm_very_secret_key");
    let shown = format!("{c:?}");
    assert!(!shown.contains("very_secret"), "{shown}");
}

#[test]
fn lang_parses_from_str() {
    assert_eq!("es".parse::<Lang>().unwrap(), Lang::Es);
    assert_eq!("EN".parse::<Lang>().unwrap(), Lang::En);
    assert!("fr".parse::<Lang>().is_err());
    assert_eq!(Lang::Es.as_str(), "es");
}

#[test]
fn stream_synonyms_serialize_as_given() {
    let e = Email::new("a@acme.example", "b@example.com", "S").stream(Stream::Other("marketing".into()));
    assert_eq!(serde_json::to_value(&e).unwrap()["stream"], "marketing");
}
