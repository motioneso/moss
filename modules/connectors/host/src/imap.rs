//! IMAP mail connect in the host. It owns the provider presets, tests the login against
//! the mail servers and seals the password. The server settings come from the preset, never
//! from the request, and no answer to the package carries the password.
use crate::mail_probe::{probe, Servers, Smtp, Trust};
use crate::store;
use anyhow::{anyhow, bail, ensure, Result};
use moss_module_host::runtime::Request;
use portability::secrets::JsonSecretCipher;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use std::net::IpAddr;
use uuid::Uuid;

pub(crate) fn preset(provider: &str) -> Option<Servers> {
    let (imap, imap_tls, smtp, smtp_port, security) = match provider {
        "imap-gmail" => (
            "imap.gmail.com:993",
            true,
            "smtp.gmail.com",
            465,
            Smtp::ImplicitTls,
        ),
        "imap-yahoo" => (
            "imap.mail.yahoo.com:993",
            true,
            "smtp.mail.yahoo.com",
            465,
            Smtp::ImplicitTls,
        ),
        "imap-proton" => ("127.0.0.1:1143", false, "127.0.0.1", 1025, Smtp::None),
        "imap-icloud" => (
            "imap.mail.me.com:993",
            true,
            "smtp.mail.me.com",
            587,
            Smtp::Starttls,
        ),
        "imap-fastmail" => (
            "imap.fastmail.com:993",
            true,
            "smtp.fastmail.com",
            465,
            Smtp::ImplicitTls,
        ),
        _ => return None,
    };
    let (host, port) = imap.split_once(':')?;
    Some(Servers {
        imap_host: host.into(),
        imap_port: port.parse().ok()?,
        imap_tls,
        smtp_host: smtp.into(),
        smtp_port,
        smtp_security: security,
    })
}

fn security_name(security: Smtp) -> &'static str {
    match security {
        Smtp::ImplicitTls => "implicit_tls",
        Smtp::Starttls => "starttls",
        Smtp::None => "none",
    }
}

/// Where the login test goes. Production uses each provider's own servers and the bundled
/// public certificates. A test-only setting points every provider at a stand-in on this
/// machine and trusts only the certificates it lists.
#[derive(Clone)]
pub struct MailConfig {
    stand_in: Option<(Servers, Trust)>,
}

impl MailConfig {
    pub fn production() -> Self {
        Self { stand_in: None }
    }

    /// Both servers on this machine. This exists only for tests and the test-only setting, and
    /// it refuses any address that is not loopback. `trusted` is the DER of each certificate
    /// the stand-in may present, and an empty list trusts nothing.
    pub fn test_only_loopback(servers: Servers, trusted: Vec<Vec<u8>>) -> Result<Self> {
        for host in [&servers.imap_host, &servers.smtp_host] {
            let loopback =
                host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
            ensure!(
                loopback,
                "The test-only mail servers must be on this machine"
            );
        }
        Ok(Self {
            stand_in: Some((
                servers,
                Trust {
                    only: Some(trusted),
                },
            )),
        })
    }

    /// The test-only setting: both servers on 127.0.0.1 at the given ports, and at most one
    /// trusted certificate as PEM text. `smtp` is `implicit_tls`, `starttls` or `none`.
    pub fn test_only_ports(
        imap_port: u16,
        imap_tls: bool,
        smtp_port: u16,
        smtp: &str,
        trusted_pem: Option<&str>,
    ) -> Result<Self> {
        use tokio_rustls::rustls::pki_types::{pem::PemObject, CertificateDer};
        let smtp_security = match smtp {
            "implicit_tls" => Smtp::ImplicitTls,
            "starttls" => Smtp::Starttls,
            "none" => Smtp::None,
            _ => bail!("The test-only smtp security must be implicit_tls, starttls or none"),
        };
        let trusted = match trusted_pem {
            Some(pem) => CertificateDer::pem_slice_iter(pem.as_bytes())
                .map(|c| {
                    c.map(|c| c.to_vec())
                        .map_err(|_| anyhow!("The test-only certificate is not PEM"))
                })
                .collect::<Result<Vec<_>>>()?,
            None => vec![],
        };
        let servers = Servers {
            imap_host: "127.0.0.1".into(),
            imap_port,
            imap_tls,
            smtp_host: "127.0.0.1".into(),
            smtp_port,
            smtp_security,
        };
        Self::test_only_loopback(servers, trusted)
    }

    pub(crate) fn servers(&self, provider: &str) -> Option<(Servers, Trust)> {
        match &self.stand_in {
            Some(found) => Some(found.clone()),
            None => preset(provider).map(|s| (s, Trust::default())),
        }
    }
}

pub async fn run(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &MailConfig,
    request: &Request,
) -> Result<Value> {
    let p = &request.parameters;
    let (provider, username, password) = (
        store::text(p, "providerId")?,
        store::text(p, "username")?,
        store::text(p, "password")?,
    );
    let Some((servers, trust)) = config.servers(provider) else {
        bail!("Unknown imap provider");
    };
    let outcome = probe(&servers, &trust, username, password).await;
    match (request.resource.as_str(), outcome.as_str()) {
        ("connectors.imap-test", result) => Ok(json!({"result":result})),
        ("connectors.imap-connect", "ok") => {
            // The sealed bundle holds the preset servers, as the old server wrote it.
            let real = preset(provider).ok_or_else(|| anyhow!("Unknown imap provider"))?;
            let bundle = json!({
                "kind":"imap-password","providerId":provider,"username":username,"password":password,
                "imapHost":real.imap_host,"imapPort":real.imap_port,"imapTls":real.imap_tls,
                "smtpHost":real.smtp_host,"smtpPort":real.smtp_port,
                "smtpSecurity":security_name(real.smtp_security),
            });
            let account = upsert(cx, cipher, provider, bundle).await?;
            let disabled_google_email_ids = if provider == "imap-gmail" {
                disable_google_duplicate_email_grant(cx).await?
            } else {
                Vec::new()
            };
            Ok(json!({
                "account": account,
                "disabledGoogleEmailIds": disabled_google_email_ids,
            }))
        }
        ("connectors.imap-connect", result) => Ok(json!({"result":result})),
        _ => bail!("Unknown connectors resource"),
    }
}

/// When Gmail is connected by app password alongside an active Google OAuth account,
/// switch off the Google account's email grant so Moss does not sync or list duplicate mail
/// while keeping Google Calendar enabled. Returns the affected Google account IDs so the guest
/// can also unschedule their `email-monitor`.
async fn disable_google_duplicate_email_grant(cx: &DataContext) -> Result<Vec<String>> {
    let rows = cx
        .db()
        .query(
            "SELECT id::text FROM app.connector_accounts
              WHERE provider_id = 'google' AND status = 'active'",
            &[],
        )
        .await?;
    let mut disabled = Vec::new();
    for row in rows {
        let google_id: String = row.get(0);
        let key = moss_connectors::grants::key(&google_id);
        let existing = store::preference(cx, &key).await?;
        let calendar = moss_connectors::grants::is_granted(&existing, "calendar");
        let value = json!({"email": false, "calendar": calendar});
        cx.db()
            .execute(
                "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
                 VALUES (app.current_actor_user_id(), $1, $2, now())
                 ON CONFLICT (owner_user_id, key) DO UPDATE
                   SET value_json = EXCLUDED.value_json,
                       revision = app.preferences.revision + 1,
                       updated_at = EXCLUDED.updated_at",
                &[&key, &value],
            )
            .await?;
        disabled.push(google_id);
    }
    Ok(disabled)
}

/// Updates the person's account for this provider or creates it, with the provider's default scopes.
async fn upsert(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    provider: &str,
    bundle: Value,
) -> Result<Value> {
    let scopes: Vec<String> = cx
        .db()
        .query_opt(
            "SELECT default_scopes FROM app.connector_definitions WHERE provider_id = $1",
            &[&provider],
        )
        .await?
        .map(|row| row.get(0))
        .unwrap_or_default();
    let existing = cx
        .db()
        .query_opt(
            "SELECT id FROM app.connector_accounts WHERE provider_id = $1",
            &[&provider],
        )
        .await?;
    match existing {
        Some(row) => {
            let id: Uuid = row.get(0);
            store::update(
                cx,
                cipher,
                &json!({"id":id.to_string(),"scopes":scopes,"status":"active","tokenPayload":bundle}),
            )
            .await
        }
        None => store::create(
            cx,
            cipher,
            &json!({"providerId":provider,"scopes":scopes,"status":"active","tokenPayload":bundle}),
        )
        .await,
    }
}
