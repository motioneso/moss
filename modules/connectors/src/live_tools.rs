//! Live read tools. Mail reads use whichever mail connection works, the app-password one first,
//! and the calendar reads the Google account, after the feature grant check. Failures carry a plain message only.
use crate::{grants, kv, Error, Result};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moss_module_sdk::Host;
use serde_json::{json, Value};

const MESSAGES_DEFAULT: i64 = 10;
const MESSAGES_MAX: i64 = 20;
const EVENTS_DEFAULT: i64 = 20;
const EVENTS_MAX: i64 = 50;
const BODY_CHARS: usize = 12_000;
const WINDOW_DAYS: i64 = 14;

fn clamp(value: &Value, fallback: i64, max: i64) -> i64 {
    value
        .as_f64()
        .map_or(fallback, |n| (n.floor() as i64).clamp(1, max))
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

const NOT_CONNECTED: &str =
    "Gmail isn't connected. Connect Gmail with an app password in Connections.";
const GOOGLE_REVOKED: &str = "The Google connection is revoked. Reconnect it or remove it in Connections, or connect Gmail with an app password.";
const APP_PASSWORD_REJECTED: &str =
    "Gmail rejected the app password. Connect Gmail again with a new app password in Connections.";
const GOOGLE_ERRORED: &str = "The Google connection has a problem. Remove it in Connections and connect Gmail with an app password.";
const APP_PASSWORD_ERRORED: &str =
    "The Gmail app-password connection has a problem. Try again shortly, or connect Gmail again in Connections.";
const UNREACHABLE: &str = "Your mail could not be reached. Try again shortly.";
const MAIL_NOT_CONNECTED: &str = "MAIL_NOT_CONNECTED";
/// A live mail search reads this many of the newest messages from an app-password connection.
const IMAP_SCAN: usize = 40;
const IMAP_ID: &str = "imap:";

/// A plain answer the model can repeat. It is a normal reply, not a failed tool call, so the
/// reason reaches the person instead of a generic "could not run".
fn plain(message: &str, code: &str) -> Value {
    json!({"data":{"error":message,"code":code}})
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Imap,
    Google,
}

struct Pick {
    id: String,
    kind: Kind,
}

/// Why no mail account can answer, from the accounts the person has.
fn nothing_usable(accounts: &[&Value]) -> &'static str {
    let broken = |is: &dyn Fn(&Value) -> bool, status: &str| {
        accounts.iter().any(|a| is(a) && a["status"] == status)
    };
    let google = |a: &Value| a["providerId"] == "google";
    let imap = |a: &Value| a["providerType"] == "imap";
    if broken(&imap, "revoked") && !broken(&google, "revoked") && !broken(&google, "error") {
        APP_PASSWORD_REJECTED
    } else if broken(&google, "revoked") {
        GOOGLE_REVOKED
    } else if broken(&google, "error") {
        GOOGLE_ERRORED
    } else if broken(&imap, "error") {
        APP_PASSWORD_ERRORED
    } else {
        NOT_CONNECTED
    }
}

/// The mail accounts to try, app-password connections first. A revoked or errored account is
/// never tried, so an old Google sign-in cannot block a working app-password connection.
/// `Err` holds the plain answer when no account can be used.
fn mail_accounts(host: &impl Host) -> Result<std::result::Result<Vec<Pick>, Value>> {
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let all: Vec<&Value> = setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["providerId"] == "google" || a["providerType"] == "imap")
        .collect();
    // An account answers mail only when its saved grants, limited by its sign-in scopes, allow it.
    let allowed = |a: &Value| {
        let scopes: Vec<String> = a["scopes"]
            .as_array()
            .map(|s| {
                s.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let stored = &setup["grants"][a["id"].as_str().unwrap_or("")];
        if scopes.is_empty() {
            grants::is_granted(stored, "email")
        } else {
            grants::effective(&scopes, stored)["email"] == true
        }
    };
    let pick = |a: &&Value| Pick {
        id: a["id"].as_str().unwrap_or("").to_string(),
        kind: if a["providerType"] == "imap" {
            Kind::Imap
        } else {
            Kind::Google
        },
    };
    let active: Vec<&&Value> = all.iter().filter(|a| a["status"] == "active").collect();
    if active.is_empty() {
        return Ok(Err(plain(nothing_usable(&all), MAIL_NOT_CONNECTED)));
    }
    let mut granted: Vec<Pick> = active
        .into_iter()
        .filter(|a| allowed(a))
        .map(pick)
        .collect();
    granted.sort_by_key(|p| p.kind == Kind::Google);
    if granted.is_empty() {
        return Ok(Err(json!({"data":{
            "error": "Email access disabled for this account",
            "code": "CONNECTOR_FEATURE_GRANT_DISABLED",
        }})));
    }
    Ok(Ok(granted))
}

/// The one active Google account for the calendar, or a plain answer.
fn account(host: &impl Host, feature: &str) -> Result<std::result::Result<String, Value>> {
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let found = setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["providerId"] == "google" && a["status"] == "active");
    let Some(found) = found else {
        let all: Vec<&Value> = setup["accounts"].as_array().into_iter().flatten().collect();
        let google_with = |status: &str| {
            all.iter()
                .any(|a| a["providerId"] == "google" && a["status"] == status)
        };
        return Ok(Err(plain(
            if google_with("revoked") {
                "The Google connection is revoked. Reconnect it or remove it in Connections."
            } else if google_with("error") {
                "The Google connection has a problem. Remove it in Connections and connect Google again."
            } else {
                "Google Calendar isn't connected. Connect Google in Connections."
            },
            "CALENDAR_NOT_CONNECTED",
        )));
    };
    let id = found["id"].as_str().unwrap_or("").to_string();
    let scopes: Vec<String> = found["scopes"]
        .as_array()
        .map(|s| {
            s.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let stored = &setup["grants"][id.as_str()];
    let allowed = if scopes.is_empty() {
        grants::is_granted(stored, feature)
    } else {
        grants::effective(&scopes, stored)[feature] == true
    };
    if allowed {
        return Ok(Ok(id));
    }
    let what = if feature == "email" {
        "Email"
    } else {
        "Calendar"
    };
    Ok(Err(json!({"data":{
        "error": format!("{what} access disabled for this account"),
        "code": "CONNECTOR_FEATURE_GRANT_DISABLED",
    }})))
}

/// What a failed live read says, as plain words. The host answer holds no token or mail text.
fn reason(kind: Kind, read: &Value) -> Option<&'static str> {
    match (kind, read["result"].as_str()) {
        (Kind::Google, Some("inactive") | Some("auth_failed")) => Some(GOOGLE_REVOKED),
        (Kind::Imap, Some("inactive")) => Some(NOT_CONNECTED),
        (Kind::Imap, Some("auth_failed")) => Some(APP_PASSWORD_REJECTED),
        (_, Some(_)) => Some(UNREACHABLE),
        _ => None,
    }
}

/// Gmail query words that an app-password search can honour: plain words and from:, to:,
/// subject:. Other operators are skipped.
fn matches(message: &Value, query: &str) -> bool {
    let field = |name: &str| message[name].as_str().unwrap_or("").to_lowercase();
    let to = message["to"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    query.split_whitespace().all(|word| {
        let word = word.to_lowercase();
        match word.split_once(':') {
            Some(("from", v)) => v.is_empty() || field("from").contains(v),
            Some(("to", v)) => v.is_empty() || to.contains(v),
            Some(("subject", v)) => v.is_empty() || field("subject").contains(v),
            Some(_) => true,
            None => {
                field("from").contains(&word)
                    || field("subject").contains(&word)
                    || field("snippet").contains(&word)
                    || to.contains(&word)
            }
        }
    })
}

fn imap_summary(account: &str, validity: u64, m: &Value) -> Value {
    json!({
        "id": format!("{IMAP_ID}{account}:{validity}:{}", m["uid"]),
        "threadId": null, "from": m["sender"], "to": m["recipients"],
        "subject": m["subject"], "snippet": m["snippet"],
        "receivedAt": m["receivedAt"], "labelIds": [],
    })
}

fn imap_search(host: &impl Host, id: &str, query: &str, limit: usize) -> Result<Value> {
    let listing = kv(host, "get", "connectors.imap-list", json!({"accountId":id}))?;
    if listing["result"].is_string() {
        return Ok(listing);
    }
    let validity = listing["uidValidity"].as_u64().unwrap_or(0);
    let mut uids: Vec<u64> = listing["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| k["uid"].as_u64())
        .collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(IMAP_SCAN);
    let read = kv(
        host,
        "get",
        "connectors.imap-fetch",
        json!({"accountId":id,"uids":uids,"uidValidity":validity}),
    )?;
    if read["result"].is_string() {
        return Ok(read);
    }
    let mut found: Vec<Value> = read["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["unreadable"] != true)
        .map(|m| imap_summary(id, validity, m))
        .filter(|m| matches(m, query))
        .collect();
    found.sort_by(|a, b| b["receivedAt"].as_str().cmp(&a["receivedAt"].as_str()));
    found.truncate(limit);
    let skipped = read["failed"].as_array().map_or(0, Vec::len);
    Ok(json!({"messages":found,"skipped":skipped,"searchedNewest":uids.len()}))
}

pub fn search(host: &impl Host, input: &Value) -> Result<Value> {
    let picks = match mail_accounts(host)? {
        Ok(picks) => picks,
        Err(refusal) => return Ok(refusal),
    };
    let limit = clamp(&input["limit"], MESSAGES_DEFAULT, MESSAGES_MAX);
    let query = text(&input["query"]);
    let mut why = NOT_CONNECTED;
    for pick in picks {
        let read = match pick.kind {
            Kind::Imap => imap_search(host, &pick.id, query.unwrap_or(""), limit as usize)?,
            Kind::Google => {
                let mut params = json!({"accountId":pick.id,"limit":limit});
                if let Some(query) = query {
                    params["query"] = json!(query);
                }
                kv(host, "get", "connectors.live-gmail-list", params)?
            }
        };
        match reason(pick.kind, &read) {
            None => {
                let mut data = json!({"messages":read["messages"],"skipped":read["skipped"]});
                if !read["searchedNewest"].is_null() {
                    data["note"] = json!(format!(
                        "Searched only the newest {} messages from the last 30 days; older mail was not checked.",
                        read["searchedNewest"]
                    ));
                }
                return Ok(json!({ "data": data }));
            }
            Some(text) => why = text,
        }
    }
    Ok(plain(why, MAIL_NOT_CONNECTED))
}

pub fn message(host: &impl Host, input: &Value) -> Result<Value> {
    let Some(message_id) = text(&input["id"]) else {
        return Err(Error::new(400, "id is required"));
    };
    if let Some(rest) = message_id.strip_prefix(IMAP_ID) {
        return imap_message(host, rest);
    }
    let setup = match mail_accounts(host)? {
        Ok(picks) => picks,
        Err(refusal) => return Ok(refusal),
    };
    let mut why = None;
    for pick in setup.iter().filter(|p| p.kind == Kind::Google) {
        let read = kv(
            host,
            "get",
            "connectors.live-gmail-get",
            json!({"accountId":pick.id,"id":message_id}),
        )?;
        if let Some(text) = reason(Kind::Google, &read) {
            why = Some(text);
            continue;
        }
        let mut found = read["message"].clone();
        if let Some(body) = found["bodyText"].as_str() {
            found["bodyText"] = json!(body.chars().take(BODY_CHARS).collect::<String>());
        }
        return Ok(json!({"data":{"message":found}}));
    }
    Ok(plain(
        why.unwrap_or("That message id is not from a connected Gmail account. Search again."),
        MAIL_NOT_CONNECTED,
    ))
}

/// An app-password message id reads `account:validity:uid`. Only that person's own active,
/// granted accounts are asked, so a made-up id reads nothing.
fn imap_message(host: &impl Host, rest: &str) -> Result<Value> {
    let parts: Vec<&str> = rest.split(':').collect();
    let (Some(account), Some(validity), Some(uid)) = (
        parts.first().filter(|_| parts.len() == 3),
        parts.get(1).and_then(|v| v.parse::<u64>().ok()),
        parts.get(2).and_then(|v| v.parse::<u32>().ok()),
    ) else {
        return Err(Error::new(400, "id is not a message id"));
    };
    let picks = match mail_accounts(host)? {
        Ok(picks) => picks,
        Err(refusal) => return Ok(refusal),
    };
    if !picks
        .iter()
        .any(|p| p.kind == Kind::Imap && p.id == *account)
    {
        return Ok(plain(NOT_CONNECTED, MAIL_NOT_CONNECTED));
    }
    let read = kv(
        host,
        "get",
        "connectors.imap-fetch",
        json!({"accountId":account,"uids":[uid],"uidValidity":validity,"includeBody":true}),
    )?;
    if read["result"] == "changed" {
        return Ok(plain(
            "That message moved in the mailbox. Search again.",
            "MESSAGE_MOVED",
        ));
    }
    if let Some(text) = reason(Kind::Imap, &read) {
        return Ok(plain(text, MAIL_NOT_CONNECTED));
    }
    let Some(m) = read["messages"]
        .as_array()
        .and_then(|m| m.first())
        .filter(|m| m["unreadable"] != true)
    else {
        return Ok(json!({"data":{"message":null}}));
    };
    let mut found = imap_summary(account, validity, m);
    found["bodyText"] = m["bodyText"].clone();
    Ok(json!({"data":{"message":found}}))
}

pub fn events(host: &impl Host, input: &Value) -> Result<Value> {
    let clock = host.call("context", "read", "call", json!({}))?;
    let now = DateTime::parse_from_rfc3339(clock["now"].as_str().unwrap_or(""))
        .map_err(|_| Error::new(503, "Calendar clock is unavailable"))?
        .with_timezone(&Utc);
    let iso = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Millis, true);
    let min = text(&input["timeMin"]);
    let start = min
        .and_then(|m| DateTime::parse_from_rfc3339(m).ok())
        .map_or(now, |t| t.with_timezone(&Utc));
    let id = match account(host, "calendar")? {
        Ok(id) => id,
        Err(refusal) => return Ok(refusal),
    };
    let params = json!({
        "accountId": id,
        "timeMin": min.map_or_else(|| iso(now), String::from),
        "timeMax": text(&input["timeMax"]).map_or_else(|| iso(start + Duration::days(WINDOW_DAYS)), String::from),
    });
    let read = kv(host, "get", "connectors.live-calendar", params)?;
    if let Some(result) = read["result"].as_str() {
        let said = match result {
            "inactive" | "auth_failed" => {
                "The Google connection is revoked. Reconnect it or remove it in Connections."
            }
            _ => "Google Calendar could not be reached. Try again shortly.",
        };
        return Ok(plain(said, "CALENDAR_NOT_CONNECTED"));
    }
    let limit = clamp(&input["limit"], EVENTS_DEFAULT, EVENTS_MAX) as usize;
    let rows: Vec<Value> = read["events"]
        .as_array()
        .into_iter()
        .flatten()
        .take(limit)
        .map(|e| {
            let (event, meta) = (&e["event"], &e["event"]["externalMetadata"]);
            json!({
                "id": e["externalId"], "title": event["title"], "startsAt": event["startsAt"],
                "endsAt": event["endsAt"], "location": event["location"],
                "htmlLink": meta["htmlLink"], "status": meta["status"],
                "attendeeCount": meta["attendeeCount"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    Ok(json!({"data":{"events":rows}}))
}
