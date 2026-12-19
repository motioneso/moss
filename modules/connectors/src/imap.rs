//! IMAP mail connect. The guest validates the request and shapes the answer. The server
//! settings, the login test and the sealing of the password happen in the host, so the
//! password never appears in an answer.
use crate::{fastify, kv, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Map, Value};

const PROVIDERS: [&str; 5] = [
    "imap-gmail",
    "imap-yahoo",
    "imap-proton",
    "imap-icloud",
    "imap-fastmail",
];

struct Login {
    provider_id: String,
    username: String,
    password: String,
}

fn text(body: &Map<String, Value>, name: &str) -> Result<String> {
    let text = fastify::string(&body[name], name)?;
    if text.is_empty() {
        return Err(Error::new(
            400,
            format!("body/{name} must NOT have fewer than 1 characters"),
        ));
    }
    Ok(text)
}

fn login(body: &Value) -> Result<Login> {
    let body = fastify::object(body)?;
    fastify::required(body, &["providerId", "username", "password"])?;
    let provider = fastify::string(&body["providerId"], "providerId")?;
    if !PROVIDERS.contains(&provider.as_str()) {
        return Err(Error::new(
            400,
            "body/providerId must be equal to one of the allowed values",
        ));
    }
    let username = text(body, "username")?;
    let password = text(body, "password")?;
    let provider_id = fastify::trimmed(&provider, "providerId")?;
    let username = fastify::trimmed(&username, "username")?;
    let mut password = fastify::trimmed(&password, "password")?;
    // Google displays 16-letter app passwords in four-letter groups separated by spaces.
    if provider_id == "imap-gmail" {
        password.retain(|c| !c.is_ascii_whitespace());
    }
    Ok(Login {
        provider_id,
        username,
        password,
    })
}

fn params(login: &Login) -> Value {
    json!({"providerId":login.provider_id,"username":login.username,"password":login.password})
}

fn result(answer: &Value) -> Result<&str> {
    match answer["result"].as_str() {
        Some(r @ ("ok" | "auth_failed" | "imap_disabled" | "tls_failed" | "unreachable")) => Ok(r),
        _ => Err(Error::new(500, "Internal server error")),
    }
}

pub fn test_connection(host: &impl Host, body: &Value) -> Result<Value> {
    let login = login(body)?;
    let answer = kv(host, "set", "connectors.imap-test", params(&login))?;
    Ok(json!({"result":result(&answer)?}))
}

pub fn connect(host: &impl Host, body: &Value) -> Result<(u16, Value)> {
    let login = login(body)?;
    let answer = kv(host, "set", "connectors.imap-connect", params(&login))?;
    if let Some(account) = answer.get("account").filter(|a| !a.is_null()) {
        if let Some(id) = account["id"].as_str() {
            crate::mail_sync::reconcile_schedule(host, id);
            crate::mail_sync::sync_soon(host, id);
        }
        for google_id in answer["disabledGoogleEmailIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            crate::monitors::reconcile_features(host, google_id, false, true);
        }
        return Ok((201, json!({"account":account})));
    }
    let message = match result(&answer)? {
        "auth_failed" => "The mail server rejected the supplied username/password",
        "imap_disabled" => {
            "IMAP is turned off for this account. Turn on IMAP in your mail settings and try again."
        }
        "tls_failed" => "Could not establish a secure connection to the mail server",
        _ => "Could not reach the mail server",
    };
    Err(Error::new(400, message))
}
