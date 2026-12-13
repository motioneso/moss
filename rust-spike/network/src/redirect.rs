//! Plain-http answer for a server that took over an address phones already use.
//!
//! The first byte of a TLS connection is 0x16. Any other first byte on such a port is a browser
//! following an old http link. It receives a bare redirect to the https origin and nothing else:
//! no page, no sign-in and no cookie are ever served over plain http.

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{timeout, Duration},
};

const HEAD_LIMIT: usize = 8 * 1024;

/// True when the first byte of the stream starts a TLS handshake.
pub async fn is_tls(stream: &TcpStream) -> bool {
    let mut first = [0u8; 1];
    matches!(
        timeout(Duration::from_secs(10), stream.peek(&mut first)).await,
        Ok(Ok(1)) if first[0] == 0x16
    )
}

/// The redirect target for a request head, chosen from the configured https origins only.
/// The request's own host picks which configured origin to use and is never copied into the
/// answer, so a forged host cannot make the server redirect somewhere new.
pub fn target(head: &str, origins: &[String]) -> Option<String> {
    let mut lines = head.split("\r\n");
    let mut request = lines.next()?.split(' ');
    let (_method, path, version) = (request.next()?, request.next()?, request.next()?);
    if !version.starts_with("HTTP/1.") || !path.starts_with('/') || path.starts_with("//") {
        return None;
    }
    if path.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return None;
    }
    let host = lines.take_while(|line| !line.is_empty()).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("host").then(|| value.trim())
    })?;
    let host = host_without_port(host).to_ascii_lowercase();
    let origin = origins.iter().find(|origin| {
        origin
            .strip_prefix("https://")
            .map(|rest| host_without_port(rest.trim_end_matches('/')).eq_ignore_ascii_case(&host))
            .unwrap_or(false)
    })?;
    Some(format!("{}{path}", origin.trim_end_matches('/')))
}

fn host_without_port(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    authority.split(':').next().unwrap_or(authority)
}

/// Reads one request head and answers it with a redirect, or closes without a body.
pub async fn answer(mut stream: TcpStream, origins: &[String]) {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    let read = async {
        while head.len() < HEAD_LIMIT && !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return false,
                Ok(n) => head.extend_from_slice(&chunk[..n]),
            }
        }
        head.windows(4).any(|w| w == b"\r\n\r\n")
    };
    if !matches!(timeout(Duration::from_secs(5), read).await, Ok(true)) {
        return;
    }
    let Ok(text) = std::str::from_utf8(&head) else {
        return;
    };
    let reply = match target(text, origins) {
        Some(location) => format!(
            "HTTP/1.1 308 Permanent Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        ),
        None => "HTTP/1.1 421 Misdirected Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    };
    let _ = stream.write_all(reply.as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origins() -> Vec<String> {
        vec![
            "https://moss.lan:1533".into(),
            "https://localhost:1533".into(),
            "https://[::1]:1533".into(),
        ]
    }

    #[test]
    fn a_known_host_gets_its_own_https_origin_and_path() {
        let head =
            "GET /settings/sharing?a=1 HTTP/1.1\r\nHost: Moss.LAN:1533\r\nAccept: */*\r\n\r\n";
        assert_eq!(
            target(head, &origins()).as_deref(),
            Some("https://moss.lan:1533/settings/sharing?a=1")
        );
        let head = "GET / HTTP/1.1\r\nhost: [::1]:1533\r\n\r\n";
        assert_eq!(
            target(head, &origins()).as_deref(),
            Some("https://[::1]:1533/")
        );
    }

    #[test]
    fn an_unknown_host_or_odd_path_gets_no_redirect() {
        for head in [
            "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n",
            "GET //evil.example/ HTTP/1.1\r\nHost: moss.lan\r\n\r\n",
            "GET http://evil.example/ HTTP/1.1\r\nHost: moss.lan\r\n\r\n",
            "GET /a b HTTP/1.1\r\nHost: moss.lan\r\n\r\n",
            "GET / HTTP/1.1\r\n\r\n",
            "GET / SPDY/3\r\nHost: moss.lan\r\n\r\n",
        ] {
            assert_eq!(target(head, &origins()), None, "{head:?}");
        }
    }
}
