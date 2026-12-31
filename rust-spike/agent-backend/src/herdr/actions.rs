//! The service's plain HTTP calls (health, actions, artifact reads) over a local socket.

use super::Token;
use crate::{BackendError, ByteStream};
use serde_json::Value;
use std::io::Cursor;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, ReadBuf};

pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const DEFAULT_REPLY_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BUFFERED_BODY_BYTES: usize = 16 * 1024 * 1024;

#[async_trait::async_trait]
pub trait Actions: Send + Sync {
    async fn action(&self, body: Value) -> Result<Value, BackendError>;
    async fn health(&self) -> Result<Value, BackendError>;

    async fn get_json(&self, path: &str) -> Result<Value, BackendError> {
        let _ = path;
        Err(BackendError::NotFound)
    }

    async fn get_stream(&self, path: &str) -> Result<ByteStream, BackendError> {
        let _ = path;
        Err(BackendError::NotFound)
    }

    fn reply_timeout(&self) -> Duration {
        DEFAULT_REPLY_TIMEOUT
    }
}

#[derive(Debug, Clone)]
pub struct HttpActions {
    pub port: u16,
    pub token: Token,
    pub connect_timeout: Duration,
    pub reply_timeout: Duration,
}

impl HttpActions {
    pub fn new(port: u16, token: Token) -> Self {
        Self {
            port,
            token,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            reply_timeout: DEFAULT_REPLY_TIMEOUT,
        }
    }

    pub fn with_timeouts(
        port: u16,
        token: Token,
        connect_timeout: Duration,
        reply_timeout: Duration,
    ) -> Self {
        Self {
            port,
            token,
            connect_timeout,
            reply_timeout,
        }
    }

    /// Connects, writes one HTTP/1.1 request, and reads the response headers.
    /// Failure before any byte of the request is written yields `Down`.
    /// Failure after any byte of the request is written yields `Uncertain`, with no retry.
    async fn send_and_read_head(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<ResponseHead, BackendError> {
        let mut stream = tokio::time::timeout(
            self.connect_timeout,
            tokio::net::TcpStream::connect(("127.0.0.1", self.port)),
        )
        .await
        .map_err(|_| BackendError::Down)?
        .map_err(|_| BackendError::Down)?;

        let payload = body.map(|b| b.to_string()).unwrap_or_default();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            self.port,
            self.token.expose(),
            payload.len()
        );
        let req_bytes = req.as_bytes();
        let mut written = 0usize;
        let write_res = tokio::time::timeout(self.reply_timeout, async {
            while written < req_bytes.len() {
                match stream.write(&req_bytes[written..]).await {
                    Ok(0) => {
                        return Err(if written == 0 {
                            BackendError::Down
                        } else {
                            BackendError::Uncertain
                        });
                    }
                    Ok(n) => written += n,
                    Err(_) => {
                        return Err(if written == 0 {
                            BackendError::Down
                        } else {
                            BackendError::Uncertain
                        });
                    }
                }
            }
            stream.flush().await.map_err(|_| BackendError::Uncertain)?;
            Ok(())
        })
        .await;

        match write_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                return Err(if written == 0 {
                    BackendError::Down
                } else {
                    BackendError::Uncertain
                });
            }
        }

        // From here on, the request has left Moss. Any timeout, truncation, or parse error
        // produces `Uncertain`.
        let mut buf = Vec::with_capacity(1024);
        let mut chunk = [0u8; 4096];
        let split = tokio::time::timeout(self.reply_timeout, async {
            loop {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    return Ok(pos);
                }
                if buf.len() >= MAX_HEADER_BYTES {
                    return Err(BackendError::Uncertain);
                }
                let n = stream
                    .read(&mut chunk)
                    .await
                    .map_err(|_| BackendError::Uncertain)?;
                if n == 0 {
                    return Err(BackendError::Uncertain);
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        })
        .await
        .map_err(|_| BackendError::Uncertain)??;

        let head_str = String::from_utf8_lossy(&buf[..split]);
        let mut lines = head_str.split("\r\n");
        let status_line = lines.next().ok_or(BackendError::Uncertain)?;
        let code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or(BackendError::Uncertain)?;

        let mut chunked = false;
        let mut content_length = None;
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                let name = name.trim();
                let value = value.trim();
                if name.eq_ignore_ascii_case("transfer-encoding")
                    && value.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                } else if name.eq_ignore_ascii_case("content-length") {
                    if let Ok(len) = value.parse::<u64>() {
                        content_length = Some(len);
                    }
                }
            }
        }

        let leftover = buf[split + 4..].to_vec();
        Ok(ResponseHead {
            code,
            chunked,
            content_length,
            leftover,
            stream,
        })
    }

    async fn call_buffered(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Vec<u8>), BackendError> {
        let head = self.send_and_read_head(method, path, body).await?;
        let code = head.code;
        let out = tokio::time::timeout(self.reply_timeout, read_buffered_body(head))
            .await
            .map_err(|_| BackendError::Uncertain)??;
        Ok((code, out))
    }

    /// A plain GET of one of the service's own paths, buffered into memory.
    pub async fn get(&self, path: &str) -> Result<(u16, Vec<u8>), BackendError> {
        self.call_buffered("GET", path, None).await
    }
}

struct ResponseHead {
    code: u16,
    chunked: bool,
    content_length: Option<u64>,
    leftover: Vec<u8>,
    stream: tokio::net::TcpStream,
}

async fn read_buffered_body(head: ResponseHead) -> Result<Vec<u8>, BackendError> {
    if head.chunked {
        let chained = Cursor::new(head.leftover).chain(head.stream);
        let mut reader = ChunkedReader::new(BufReader::new(chained));
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = reader
                .read(&mut buf)
                .await
                .map_err(|_| BackendError::Uncertain)?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n) > MAX_BUFFERED_BODY_BYTES {
                return Err(BackendError::Uncertain);
            }
            out.extend_from_slice(&buf[..n]);
        }
        return Ok(out);
    }

    if let Some(expected) = head.content_length {
        let expected = usize::try_from(expected).map_err(|_| BackendError::Uncertain)?;
        if expected > MAX_BUFFERED_BODY_BYTES {
            return Err(BackendError::Uncertain);
        }
        let mut out = Vec::with_capacity(expected);
        let take_left = head.leftover.len().min(expected);
        out.extend_from_slice(&head.leftover[..take_left]);
        let mut stream = head.stream;
        while out.len() < expected {
            let mut buf = [0u8; 8192];
            let want = (expected - out.len()).min(buf.len());
            let n = stream
                .read(&mut buf[..want])
                .await
                .map_err(|_| BackendError::Uncertain)?;
            if n == 0 {
                return Err(BackendError::Uncertain);
            }
            out.extend_from_slice(&buf[..n]);
        }
        return Ok(out);
    }

    let mut out = head.leftover;
    if out.len() > MAX_BUFFERED_BODY_BYTES {
        return Err(BackendError::Uncertain);
    }
    let mut stream = head.stream;
    let mut buf = [0u8; 8192];
    loop {
        let n = stream
            .read(&mut buf)
            .await
            .map_err(|_| BackendError::Uncertain)?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > MAX_BUFFERED_BODY_BYTES {
            return Err(BackendError::Uncertain);
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

enum ChunkState {
    SizeLine(Vec<u8>),
    Data(usize),
    DataCrlf(usize),
    Trailer(Vec<u8>),
    Done,
}

/// Streaming HTTP/1.1 chunked transfer decoder with O(1) memory overhead.
struct ChunkedReader<R> {
    inner: R,
    state: ChunkState,
}

impl<R> ChunkedReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            state: ChunkState::SizeLine(Vec::new()),
        }
    }
}

fn read_line_step<R: AsyncBufRead + Unpin>(
    inner: &mut R,
    line: &mut Vec<u8>,
    cx: &mut Context<'_>,
) -> Poll<std::io::Result<bool>> {
    loop {
        let avail = match Pin::new(&mut *inner).poll_fill_buf(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(b)) => b,
        };
        if avail.is_empty() {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated chunked stream",
            )));
        }
        if let Some(nl) = avail.iter().position(|&b| b == b'\n') {
            let take = nl + 1;
            if line.len() + take > 4096 {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "chunk header line too long",
                )));
            }
            line.extend_from_slice(&avail[..take]);
            Pin::new(&mut *inner).consume(take);
            return Poll::Ready(Ok(true));
        }
        let len = avail.len();
        if line.len() + len > 4096 {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunk header line too long",
            )));
        }
        line.extend_from_slice(avail);
        Pin::new(&mut *inner).consume(len);
    }
}

impl<R: AsyncBufRead + Unpin> AsyncRead for ChunkedReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        loop {
            match &mut this.state {
                ChunkState::Done => return Poll::Ready(Ok(())),
                ChunkState::SizeLine(line) => {
                    match read_line_step(&mut this.inner, line, cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(_)) => {}
                    }
                    let raw = String::from_utf8_lossy(line);
                    let hex = raw.split(';').next().unwrap_or("").trim();
                    let size = usize::from_str_radix(hex, 16).map_err(|_| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "bad chunk size")
                    })?;
                    this.state = if size == 0 {
                        ChunkState::Trailer(Vec::new())
                    } else {
                        ChunkState::Data(size)
                    };
                }
                ChunkState::Data(remaining) => {
                    let avail = match Pin::new(&mut this.inner).poll_fill_buf(cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(b)) => b,
                    };
                    if avail.is_empty() {
                        return Poll::Ready(Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "truncated chunk payload",
                        )));
                    }
                    let take = avail.len().min(*remaining).min(buf.remaining());
                    buf.put_slice(&avail[..take]);
                    Pin::new(&mut this.inner).consume(take);
                    *remaining -= take;
                    if *remaining == 0 {
                        this.state = ChunkState::DataCrlf(0);
                    }
                    return Poll::Ready(Ok(()));
                }
                ChunkState::DataCrlf(skipped) => {
                    let avail = match Pin::new(&mut this.inner).poll_fill_buf(cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(b)) => b,
                    };
                    if avail.is_empty() {
                        return Poll::Ready(Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "truncated chunk terminator",
                        )));
                    }
                    let need = 2 - *skipped;
                    let take = avail.len().min(need);
                    Pin::new(&mut this.inner).consume(take);
                    *skipped += take;
                    if *skipped == 2 {
                        this.state = ChunkState::SizeLine(Vec::new());
                    }
                }
                ChunkState::Trailer(line) => {
                    match read_line_step(&mut this.inner, line, cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(_)) => {}
                    }
                    if line == b"\r\n" || line == b"\n" {
                        this.state = ChunkState::Done;
                        return Poll::Ready(Ok(()));
                    }
                    line.clear();
                }
            }
        }
    }
}

fn error_reason(out: &[u8], fallback: &str) -> String {
    if let Ok(v) = serde_json::from_slice::<Value>(out) {
        if let Some(msg) = v
            .get("error")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return msg.to_string();
        }
    }
    if let Ok(text) = std::str::from_utf8(out) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(400).collect();
        }
    }
    fallback.to_string()
}

/// Exact-length streaming reader that surfaces `UnexpectedEof` if the peer closes early.
struct ExactLenReader<R> {
    inner: R,
    remaining: u64,
}

impl<R> ExactLenReader<R> {
    fn new(inner: R, len: u64) -> Self {
        Self {
            inner,
            remaining: len,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ExactLenReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.remaining == 0 || buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let limit = (this.remaining as usize).min(buf.remaining());
        let mut sub = ReadBuf::new(buf.initialize_unfilled_to(limit));
        match Pin::new(&mut this.inner).poll_read(cx, &mut sub) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {
                let n = sub.filled().len();
                if n == 0 {
                    return Poll::Ready(Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "truncated response body",
                    )));
                }
                buf.advance(n);
                this.remaining -= n as u64;
                Poll::Ready(Ok(()))
            }
        }
    }
}

#[async_trait::async_trait]
impl Actions for HttpActions {
    async fn action(&self, body: Value) -> Result<Value, BackendError> {
        let (code, out) = self
            .call_buffered("POST", "/api/action", Some(&body))
            .await?;
        if !(200..300).contains(&code) {
            return Err(BackendError::Refused(error_reason(
                &out,
                "the service refused it",
            )));
        }
        let v: Value = serde_json::from_slice(&out).map_err(|_| BackendError::Uncertain)?;
        if v.get("ok") == Some(&Value::Bool(false)) {
            let why = v
                .get("error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("the service refused the request");
            return Err(BackendError::Refused(why.to_string()));
        }
        if let Some(e) = v.get("error").and_then(Value::as_str) {
            let why = e.trim();
            return Err(BackendError::Refused(if why.is_empty() {
                "the service refused the request".into()
            } else {
                why.to_string()
            }));
        }
        Ok(v)
    }

    async fn health(&self) -> Result<Value, BackendError> {
        let (code, out) = self
            .call_buffered("GET", "/api/health", None)
            .await
            .map_err(|_| BackendError::Down)?;
        if code != 200 {
            return Err(BackendError::Down);
        }
        serde_json::from_slice(&out).map_err(|_| BackendError::Down)
    }

    async fn get_json(&self, path: &str) -> Result<Value, BackendError> {
        let (code, out) = self.call_buffered("GET", path, None).await?;
        if code == 404 {
            return Err(BackendError::NotFound);
        }
        if !(200..300).contains(&code) {
            return Err(BackendError::Refused(error_reason(
                &out,
                "the service refused it",
            )));
        }
        serde_json::from_slice(&out).map_err(|_| BackendError::Uncertain)
    }

    async fn get_stream(&self, path: &str) -> Result<ByteStream, BackendError> {
        let head = self.send_and_read_head("GET", path, None).await?;
        if head.code == 404 {
            return Err(BackendError::NotFound);
        }
        if !(200..300).contains(&head.code) {
            return Err(BackendError::Refused(
                "the service refused the file request".into(),
            ));
        }
        let chained = Cursor::new(head.leftover).chain(head.stream);
        let stream: ByteStream = if head.chunked {
            Box::pin(ChunkedReader::new(BufReader::new(chained)))
        } else if let Some(len) = head.content_length {
            Box::pin(ExactLenReader::new(chained, len))
        } else {
            Box::pin(chained)
        };
        Ok(stream)
    }

    fn reply_timeout(&self) -> Duration {
        self.reply_timeout
    }
}
