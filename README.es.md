# Hermaily para Rust

Cliente oficial de Rust para [Hermaily](https://hermaily.com), correo transaccional y masivo alojado en la Unión
Europea.

- Un cliente asíncrono de la API nativa (`https://api.hermaily.com/v1`): envía un mensaje o un lote de hasta 500,
  sigue un mensaje y sus eventos, consulta el dominio de la clave y da de alta contactos con prueba de
  consentimiento.
- Un verificador y un lector de los webhooks de Hermaily (`X-Hermaily-Signature`, HMAC-SHA256, comparación en tiempo
  constante).
- HTTPS con rustls: sin OpenSSL.

[Read in English](https://github.com/davefx/hermaily-rs/blob/main/README.md)

## Requisitos

- Rust 1.85 o posterior, y un runtime asíncrono (los ejemplos usan Tokio)
- Una clave de API de Hermaily (`hm_...`) de un dominio verificado: <https://app.hermaily.com/api-keys>

## Instalación

```bash
cargo add hermaily
cargo add tokio --features macros,rt-multi-thread
```

## Enviar un correo

```rust,no_run
use hermaily::{Attachment, Client, Email};

#[tokio::main]
async fn main() -> Result<(), hermaily::Error> {
    let client = Client::new(std::env::var("HERMAILY_API_KEY").expect("HERMAILY_API_KEY"));

    let email = Email::new("Acme <hola@acme.example>", "lucia@example.com", "Tu pedido va de camino")
        .html("<p>Hola, Lucía: tu pedido 48213 ha salido.</p>")
        .text("Hola, Lucía: tu pedido 48213 ha salido.")
        .attachment(Attachment::new("factura-48213.pdf", std::fs::read("factura-48213.pdf").unwrap()))
        .tag("envios")
        .metadata("order_id", "48213");

    let accepted = client.send(&email).await?;
    println!("{} está {}", accepted.id, accepted.status); // "queued", "held" o "suppressed"
    Ok(())
}
```

Que `send` termine bien significa aceptado, no entregado. Si todos los destinatarios están en la lista de supresión,
Hermaily acepta el mensaje igualmente (estado `suppressed`) y no se envía nada; sigue los mensajes con `get_message`
o con webhooks.

`Email` tiene un método para cada campo de `SendRequest` de la API:

| Método | Campo |
| --- | --- |
| `Email::new(from, to, subject)`, `.to(..)`, `.cc(..)`, `.bcc(..)`, `.reply_to(..)` | `from`, `to`, `cc`, `bcc`, `reply_to` (se admite `Nombre <correo>`) |
| `.html(..)`, `.text(..)` | `html`, `text` (uno de los dos o ambos) |
| `.attachment(Attachment::new(nombre, bytes))`, `Attachment::inline(nombre, bytes, cid)` | `attachments[]` (el base64 se hace solo; los archivos en línea se citan como `cid:...`) |
| `.header(nombre, valor)` | `headers` |
| `.tag(..)` | `tags` (hasta 10) |
| `.metadata(clave, valor)` | `metadata` (vuelve en cada webhook) |
| `.stream(Stream::Broadcast)` | `stream` (un destinatario por mensaje, planes de pago) |
| `.track_opens(bool)`, `.track_clicks(bool)` | `track_opens`, `track_clicks` |

## Configuración

```rust,no_run
use std::time::Duration;
use hermaily::{Client, Lang};

# fn main() -> Result<(), hermaily::Error> {
let client = Client::builder("hm_...")
    .lang(Lang::Es)                          // mensajes de error en español (por defecto, inglés)
    .timeout(Duration::from_secs(10))        // por petición (por defecto, 30 s)
    .base_url("https://api.hermaily.com")    // el valor por defecto
    // .http_client(mi_cliente_reqwest)      // tu propio reqwest::Client (proxy, backend TLS...)
    .build()?;
# Ok(()) }
```

El crate reexporta el `reqwest` que usa (`hermaily::reqwest`), así que un cliente propio siempre tiene la versión
correcta. La característica `rustls`, activa por defecto, da HTTPS con rustls. Con `default-features = false`, pasa
un `reqwest::Client` construido con el backend TLS que prefieras.

## Otras operaciones

```rust,no_run
use hermaily::{Client, Contact, Email};

# async fn run(client: Client) -> Result<(), hermaily::Error> {
// Hasta 500 mensajes; cada uno se acepta o se rechaza por separado, en orden.
let emails = vec![
    Email::new("hola@acme.example", "ana@example.com", "Bienvenida").text("Hola, Ana"),
    Email::new("hola@acme.example", "luis@example.com", "Bienvenida").text("Hola, Luis"),
];
for result in client.send_batch(&emails).await? {
    match result {
        Ok(accepted) => println!("aceptado {}", accepted.id),
        Err(e) => eprintln!("rechazado: {} ({})", e.message, e.code),
    }
}

// Un mensaje y sus eventos, del más antiguo al más reciente.
let message = client.get_message("0b5e0bd8-61c8-4c4c-9f8f-2d1f1d8e9d11").await?;
println!("{}: {} eventos", message.status, message.events.len());

// El dominio de la clave y si puede enviar.
let domain = client.domain().await?;
println!("{} verified={} can_send={}", domain.domain, domain.verified, domain.can_send);

// Alta o actualización de un contacto con prueba de consentimiento.
let contact = Contact::new("lucia@example.com", "Quiero recibir el boletín mensual")
    .first_name("Lucía")
    .list_id("5f0c2b1e-8a7d-4c1e-9b0a-1d2e3f4a5b6c")
    .consent_source("signup-form");
client.upsert_contact(&contact).await?;
# Ok(()) }
```

## Errores

Todas las llamadas devuelven `Result<_, hermaily::Error>`:

- `Error::Api { status, code, message, request_id }`: la API contestó con un error. `code` es uno de
  `unauthorized`, `forbidden`, `not_found`, `validation`, `conflict`, `rate_limited`, `quota_exceeded`,
  `internal` (`ErrorCode`), y `message` va en el idioma del cliente. Un cuerpo que el servidor no puede leer se
  rechaza con una explicación en texto plano: entonces `code` es `None` y `message` es ese texto. `request_id` es la
  cabecera `x-request-id`, útil si escribes a soporte.
- `Error::Http`: errores de conexión, TLS o tiempo de espera (de reqwest).
- `Error::Decode`: una respuesta correcta que no se ajusta al contrato de la API.
- `Error::Config`: una URL base no válida.

`rate_limited` e `internal` se pueden reintentar más tarde; Hermaily no envía la cabecera `Retry-After`.

```rust,no_run
use hermaily::{Client, Email, Error, ErrorCode};

# async fn run(client: Client, email: Email) {
match client.send(&email).await {
    Ok(accepted) => println!("en cola {}", accepted.id),
    Err(Error::Api { code: Some(ErrorCode::RateLimited), .. }) => { /* reintentar más tarde */ }
    Err(e) => eprintln!("{e}"), // "Clave de API no válida (code unauthorized, HTTP 401)"
}
# }
```

## Webhooks

Hermaily firma cada webhook con `X-Hermaily-Signature: t=<segundos unix>,v1=<hex HMAC-SHA256(secreto, "<t>." + cuerpo)>`.
`Webhook` la comprueba sobre el cuerpo en bruto, en tiempo constante, y rechaza las firmas de más de 5 minutos
(configurable; `Duration::ZERO` desactiva la comprobación). Todos los formatos de webhook llevan esta cabecera, así
que el verificador sirve sea cual sea el formato que elegiste en el panel. `webhook::parse` lee el formato nativo en
un `WebhookEvent`.

```rust
use hermaily::webhook::{EventType, Webhook, WebhookError};

fn handle(raw_body: &[u8], signature_header: &str) -> u16 {
    let webhook = Webhook::new("hmwh_tu_secreto"); // normalmente, de una variable de entorno
    let event = match webhook.verify_and_parse(raw_body, signature_header) {
        Ok(event) => event,
        Err(WebhookError::InvalidPayload(_)) => return 400,
        Err(_) => return 401, // firma ausente, mal formada, caducada o incorrecta
    };
    if event.event_type == EventType::Bounce {
        // event.recipient, event.data["diagnostic"], event.message.metadata["order_id"] ...
    }
    204
}
# let body = br#"{"id":"1","type":"bounce","occurred_at":"2026-11-21T10:42:03Z","message":{},"data":{}}"#;
# let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
# assert_eq!(handle(body, &Webhook::new("hmwh_tu_secreto").sign(body, now)), 204);
```

Con axum, hyper o cualquier otra cosa construida sobre el crate `http`, toma el cuerpo como bytes en bruto y pasa
las cabeceras:

```rust
use hermaily::webhook::{self, Webhook};

// En axum: async fn hook(headers: HeaderMap, body: Bytes) -> StatusCode { handle(&headers, &body) }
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

Tipos de evento: `send`, `delivery`, `delivery_delay`, `bounce`, `complaint`, `reject`, `open`, `click`,
`rendering_failure`, `unsubscribe`; un tipo que esta versión aún no conoce llega como `EventType::Other`. La entrega
es al menos una vez: usa `event.id` para descartar duplicados. Para probar tu endpoint,
`webhook.sign(cuerpo, marca_de_tiempo)` devuelve la cabecera que enviaría Hermaily.

## SMTP con lettre

La API de Hermaily recibe mensajes estructurados, no MIME en bruto, así que este crate no tiene adaptador para el
`Message` de lettre. Si tu aplicación ya construye los mensajes con [lettre](https://crates.io/crates/lettre),
envíalos por el relay SMTP: `smtp.hermaily.com`, puerto 587 con STARTTLS (o 465 con TLS implícito), usuario
`apikey` y tu clave de API como contraseña.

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
        .from("Acme <hola@acme.example>".parse()?)
        .to("Lucía <lucia@example.com>".parse()?)
        .subject("Tu pedido va de camino")
        .header(ContentType::TEXT_PLAIN)
        .body(String::from("Hola, Lucía: tu pedido 48213 ha salido."))?;
    // Opcional: una etiqueta (repite la cabecera para varias) y el flujo masivo.
    email.headers_mut().insert_raw(HeaderValue::new(
        HeaderName::new_from_ascii_str("X-Hermaily-Tag"),
        "envios".to_string(),
    ));

    let mailer = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay("smtp.hermaily.com")?
        .port(587)
        .credentials(Credentials::new("apikey".to_string(), std::env::var("HERMAILY_API_KEY")?))
        .build();
    mailer.send(email).await?;
    Ok(())
}
```

Por SMTP, `X-Hermaily-Tag` pone una etiqueta y `X-Hermaily-Stream: broadcast` elige el flujo masivo. El relay no
tiene campo de metadatos ni reescribe los enlaces (sin seguimiento de clics); para eso, usa la API.

## Desarrollo

```bash
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

Las pruebas usan un servidor HTTP simulado (wiremock) y vectores de firma de webhooks calculados con openssl
exactamente como firma el servidor de Hermaily. No necesitan red ni clave de API.

## Licencia

MIT. Consulta [LICENSE](https://github.com/davefx/hermaily-rs/blob/main/LICENSE).
