//! Sends one email through the Hermaily API.
//!
//! ```bash
//! HERMAILY_API_KEY=hm_... cargo run --example send -- "Acme <hello@acme.example>" lucia@example.com
//! ```
//!
//! Add `HERMAILY_LANG=es` for error messages in Spanish.

use hermaily::{Client, Email, Lang};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        eprintln!("usage: cargo run --example send -- <from> <to>");
        std::process::exit(2);
    };
    let key = std::env::var("HERMAILY_API_KEY").map_err(|_| "set HERMAILY_API_KEY")?;
    let lang: Lang = std::env::var("HERMAILY_LANG").as_deref().unwrap_or("en").parse()?;

    let client = Client::builder(key).lang(lang).build()?;
    let email = Email::new(from, to, "Hello from hermaily-rs")
        .text("It works: this message was sent with the Hermaily Rust client.")
        .html("<p>It works: this message was sent with the <strong>Hermaily</strong> Rust client.</p>")
        .tag("example");

    match client.send(&email).await {
        Ok(accepted) => println!("accepted {} ({})", accepted.id, accepted.status),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    Ok(())
}
