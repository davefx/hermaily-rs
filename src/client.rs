//! Cliente asíncrono de la API `/v1`.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use reqwest::{Method, StatusCode, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::Error;
use crate::types::{
    Accepted, BatchEntry, BatchResult, Contact, ContactCreated, Email, ErrorDetail, KeyDomain, Message,
};

/// Default base URL of the API.
pub const DEFAULT_BASE_URL: &str = "https://api.hermaily.com";

/// Default timeout of each request.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

const USER_AGENT: &str = concat!("hermaily-rs/", env!("CARGO_PKG_VERSION"));

/// Language of the error messages returned by the API (sent as `Accept-Language`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Lang {
    /// English (the client's default).
    #[default]
    En,
    /// Spanish.
    Es,
}

impl Lang {
    /// `en` or `es`.
    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }
}

impl FromStr for Lang {
    type Err = Error;

    /// Parses `en` or `es` (any case).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" => Ok(Lang::En),
            "es" => Ok(Lang::Es),
            other => Err(Error::Config(format!(
                "unsupported language {other:?}: use \"en\" or \"es\""
            ))),
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Async client of the Hermaily API. Cheap to clone: clones share the connection pool.
///
/// ```no_run
/// # async fn run() -> Result<(), hermaily::Error> {
/// use hermaily::{Client, Email, Lang};
///
/// let client = Client::builder(std::env::var("HERMAILY_API_KEY").unwrap())
///     .lang(Lang::Es)
///     .build()?;
/// let accepted = client
///     .send(&Email::new("Acme <hello@acme.example>", "lucia@example.com", "Hello").text("Hi Lucía"))
///     .await?;
/// println!("{} {}", accepted.id, accepted.status);
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    api_key: String,
    base_url: Url,
    lang: Lang,
    timeout: Duration,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base_url.as_str())
            .field("lang", &self.lang)
            .field("timeout", &self.timeout)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Builder of a [`Client`], from [`Client::builder`].
#[derive(Debug)]
#[must_use]
pub struct ClientBuilder {
    api_key: String,
    base_url: String,
    lang: Lang,
    timeout: Duration,
    http: Option<reqwest::Client>,
}

impl ClientBuilder {
    /// Base URL of the API (default [`DEFAULT_BASE_URL`]). A path is kept: `https://proxy.example/hermaily`
    /// sends to `https://proxy.example/hermaily/v1/send`.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Language of the API error messages (default [`Lang::En`]).
    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }

    /// Timeout of each request (default [`DEFAULT_TIMEOUT`]). It also applies to a custom
    /// [`http_client`](Self::http_client).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Uses your own `reqwest::Client` (proxy, TLS backend, connection pool shared with the rest of your
    /// application...). Without it, the client builds one with rustls (the default `rustls` feature).
    pub fn http_client(mut self, client: reqwest::Client) -> Self {
        self.http = Some(client);
        self
    }

    /// Builds the client. Fails with [`Error::Config`] if the base URL is not an absolute http or https URL,
    /// or with [`Error::Http`] if the default HTTP client cannot be built.
    pub fn build(self) -> Result<Client, Error> {
        let mut base_url = Url::parse(&self.base_url)
            .map_err(|e| Error::Config(format!("invalid base URL {:?}: {e}", self.base_url)))?;
        if !matches!(base_url.scheme(), "http" | "https") {
            return Err(Error::Config(format!(
                "the base URL must be http or https: {:?}",
                self.base_url
            )));
        }
        if !base_url.path().ends_with('/') {
            let path = format!("{}/", base_url.path());
            base_url.set_path(&path);
        }
        let http = match self.http {
            Some(c) => c,
            None => reqwest::Client::builder().build()?,
        };
        Ok(Client {
            http,
            api_key: self.api_key,
            base_url,
            lang: self.lang,
            timeout: self.timeout,
        })
    }
}

impl Client {
    /// A client with the default settings.
    ///
    /// # Panics
    ///
    /// If the HTTP client cannot be built (no TLS backend available), like `reqwest::Client::new`. Use
    /// [`Client::builder`] to handle that as an error.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::builder(api_key)
            .build()
            .expect("could not build the Hermaily HTTP client")
    }

    /// A builder to set the base URL, language, timeout or HTTP client.
    pub fn builder(api_key: impl Into<String>) -> ClientBuilder {
        ClientBuilder {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            lang: Lang::default(),
            timeout: DEFAULT_TIMEOUT,
            http: None,
        }
    }

    /// Base URL in use (always ending in `/`).
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Language of the API error messages.
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Sends one message (`POST /v1/send`).
    ///
    /// Success means accepted, not delivered: follow the message with [`get_message`](Self::get_message) or
    /// with webhooks. If every recipient is suppressed the answer is still a success, with status
    /// [`AcceptedStatus::Suppressed`](crate::AcceptedStatus::Suppressed), and nothing is sent.
    pub async fn send(&self, email: &Email) -> Result<Accepted, Error> {
        self.request(Method::POST, self.url("v1/send"), Some(email)).await
    }

    /// Sends up to 500 messages (`POST /v1/send/batch`).
    ///
    /// Each message is admitted on its own: the result has one entry per message, in the same order, with the
    /// accepted message or its error. The call itself only fails if the whole batch is rejected.
    ///
    /// ```no_run
    /// # async fn run(client: hermaily::Client) -> Result<(), hermaily::Error> {
    /// use hermaily::Email;
    ///
    /// let emails: Vec<Email> = ["ana@example.com", "luis@example.com"]
    ///     .iter()
    ///     .map(|to| Email::new("hello@acme.example", *to, "Welcome").text("Hi!"))
    ///     .collect();
    /// for (email, result) in emails.iter().zip(client.send_batch(&emails).await?) {
    ///     match result {
    ///         Ok(accepted) => println!("{}: {}", email.to[0], accepted.id),
    ///         Err(e) => eprintln!("{}: {} ({})", email.to[0], e.message, e.code),
    ///     }
    /// }
    /// # Ok(()) }
    /// ```
    pub async fn send_batch(&self, emails: &[Email]) -> Result<Vec<Result<Accepted, ErrorDetail>>, Error> {
        let out: BatchResult = self
            .request(Method::POST, self.url("v1/send/batch"), Some(emails))
            .await?;
        Ok(out
            .data
            .into_iter()
            .map(|e| match e {
                BatchEntry::Accepted(a) => Ok(a),
                BatchEntry::Error { error } => Err(error),
            })
            .collect())
    }

    /// A message of the key's domain and its events, oldest first (`GET /v1/messages/{id}`).
    pub async fn get_message(&self, id: &str) -> Result<Message, Error> {
        let mut url = self.url("v1/messages/");
        url.path_segments_mut()
            .expect("an http(s) base URL always has path segments")
            .pop_if_empty()
            .push(id);
        self.request::<(), _>(Method::GET, url, None).await
    }

    /// The key's domain, whether it is verified and whether the account can send (`GET /v1/domain`).
    pub async fn domain(&self) -> Result<KeyDomain, Error> {
        self.request::<(), _>(Method::GET, self.url("v1/domain"), None).await
    }

    /// Adds a contact to the key's domain, or updates it, with proof of consent (`POST /v1/contacts`).
    ///
    /// A contact who unsubscribed cannot be subscribed again through the API: the error has code
    /// [`ErrorCode::Conflict`](crate::ErrorCode::Conflict).
    pub async fn upsert_contact(&self, contact: &Contact) -> Result<ContactCreated, Error> {
        self.request(Method::POST, self.url("v1/contacts"), Some(contact)).await
    }

    fn url(&self, path: &str) -> Url {
        self.base_url.join(path).expect("fixed relative paths always join")
    }

    async fn request<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: Method,
        url: Url,
        body: Option<&B>,
    ) -> Result<T, Error> {
        let mut req = self
            .http
            .request(method, url)
            .bearer_auth(&self.api_key)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::ACCEPT_LANGUAGE, self.lang.as_str())
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .timeout(self.timeout);
        if let Some(b) = body {
            req = req.json(b);
        }
        let res = req.send().await?;
        let status = res.status();
        let request_id = res
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let bytes = res.bytes().await?;
        if status.is_success() {
            return serde_json::from_slice(&bytes).map_err(|source| Error::Decode {
                status: status.as_u16(),
                source,
            });
        }
        Err(api_error(status, &bytes, request_id))
    }
}

fn api_error(status: StatusCode, body: &[u8], request_id: Option<String>) -> Error {
    #[derive(serde::Deserialize)]
    struct Envelope {
        error: ErrorDetail,
    }
    match serde_json::from_slice::<Envelope>(body) {
        Ok(Envelope { error }) => Error::Api {
            status: status.as_u16(),
            code: Some(error.code),
            message: error.message,
            request_id,
        },
        Err(_) => {
            let text = String::from_utf8_lossy(body).trim().to_string();
            Error::Api {
                status: status.as_u16(),
                code: None,
                message: if text.is_empty() {
                    status.canonical_reason().unwrap_or("error").to_string()
                } else {
                    text
                },
                request_id,
            }
        }
    }
}
