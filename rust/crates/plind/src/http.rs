//! Minimal HTTP/1.1 protocol helpers for the loopback daemon.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};

use serde::Serialize;
use serde_json::{json, Value};

pub const MAX_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_JSON_BODY_BYTES: usize = 64 * 1024;
pub const MAX_DIAGNOSTICS_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct RequestHead {
    pub method: String,
    pub path: String,
    pub query: Option<String>,
    pub version: String,
    pub headers: BTreeMap<String, String>,
    pub content_length: usize,
}

impl RequestHead {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

#[derive(Debug)]
pub struct Request {
    pub head: RequestHead,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum HeadError {
    BadRequest(String),
    TooLarge,
    Io(io::Error),
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json<T: Serialize>(status: u16, value: &T) -> Self {
        let body = match serde_json::to_vec(value) {
            Ok(bytes) => bytes,
            Err(_) => {
                br#"{"error":{"code":"internal_error","message":"failed to encode response"}}"#
                    .to_vec()
            }
        };
        Self {
            status,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body,
        }
    }

    pub fn value(status: u16, value: Value) -> Self {
        Self::json(status, &value)
    }

    pub fn error(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self::value(
            status,
            json!({
                "error": {
                    "code": code,
                    "message": message.into(),
                }
            }),
        )
    }
}

pub fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Response",
    }
}

/// Parses the request line and headers. Returns any bytes already read beyond
/// the header terminator as body prefetch.
pub fn read_head<S: Read>(stream: &mut S) -> Result<(RequestHead, Vec<u8>), HeadError> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let delimiter = b"\r\n\r\n";
    let header_end = loop {
        if let Some(position) = find_subslice(&buffer, delimiter) {
            break position;
        }
        if buffer.len() >= MAX_HEADER_BYTES {
            return Err(HeadError::TooLarge);
        }
        let remaining = MAX_HEADER_BYTES.saturating_sub(buffer.len());
        let read_len = remaining.min(chunk.len());
        let count = stream.read(&mut chunk[..read_len]).map_err(HeadError::Io)?;
        if count == 0 {
            return Err(HeadError::BadRequest(
                "connection closed before completing request headers".to_string(),
            ));
        }
        buffer.extend_from_slice(&chunk[..count]);
    };
    if buffer.len() > MAX_HEADER_BYTES + delimiter.len() {
        return Err(HeadError::TooLarge);
    }
    let head_bytes = &buffer[..header_end];
    let prefetched = buffer[header_end + delimiter.len()..].to_vec();
    let head_text = std::str::from_utf8(head_bytes)
        .map_err(|_| HeadError::BadRequest("request headers are not valid UTF-8".to_string()))?;
    let mut lines = head_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HeadError::BadRequest("missing request line".to_string()))?;
    let mut parts = request_line.split(' ');
    let method = parts
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HeadError::BadRequest("missing method".to_string()))?;
    let target = parts
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HeadError::BadRequest("missing request target".to_string()))?;
    let version = parts
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HeadError::BadRequest("missing HTTP version".to_string()))?;
    if parts.next().is_some() {
        return Err(HeadError::BadRequest("malformed request line".to_string()));
    }
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(HeadError::BadRequest(
            "unsupported HTTP version".to_string(),
        ));
    }
    if !method
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || byte == b'-')
        || method.is_empty()
        || method.len() > 16
    {
        return Err(HeadError::BadRequest("invalid method".to_string()));
    }
    if !target.starts_with('/') || target.len() > 2048 {
        return Err(HeadError::BadRequest("invalid request target".to_string()));
    }
    if target
        .chars()
        .any(|character| character.is_control() || character == '#' || character == '\\')
    {
        return Err(HeadError::BadRequest("invalid request target".to_string()));
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), Some(query.to_string())),
        None => (target.to_string(), None),
    };
    if path
        .split('/')
        .any(|segment| segment == ".." || segment == ".")
        || path.contains("//")
    {
        return Err(HeadError::BadRequest("invalid request path".to_string()));
    }
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| HeadError::BadRequest("malformed header line".to_string()))?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(HeadError::BadRequest("invalid header name".to_string()));
        }
        let name = name.to_ascii_lowercase();
        let value = value.trim_matches([' ', '\t']);
        if value
            .chars()
            .any(|character| character.is_control() && character != '\t')
        {
            return Err(HeadError::BadRequest("invalid header value".to_string()));
        }
        if matches!(
            name.as_str(),
            "host"
                | "authorization"
                | "origin"
                | "content-type"
                | "content-length"
                | "x-plin-csrf"
                | "transfer-encoding"
                | "expect"
        ) && headers.contains_key(&name)
        {
            return Err(HeadError::BadRequest(format!("duplicate header `{name}`")));
        }
        if name == "transfer-encoding" {
            return Err(HeadError::BadRequest(
                "Transfer-Encoding is not supported".to_string(),
            ));
        }
        if name == "expect" {
            return Err(HeadError::BadRequest(
                "Expect header is not supported".to_string(),
            ));
        }
        headers.insert(name, value.to_string());
    }
    let content_length = match headers.get("content-length") {
        Some(value) => {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(HeadError::BadRequest(
                    "invalid Content-Length header".to_string(),
                ));
            }
            value
                .parse::<usize>()
                .map_err(|_| HeadError::BadRequest("Content-Length is too large".to_string()))?
        }
        None => 0,
    };
    Ok((
        RequestHead {
            method: method.to_string(),
            path,
            query,
            version: version.to_string(),
            headers,
            content_length,
        },
        prefetched,
    ))
}

/// Reads exactly `content_length` body bytes using already-prefetched bytes.
pub fn read_body<S: Read>(
    stream: &mut S,
    prefetched: &mut Vec<u8>,
    content_length: usize,
) -> Result<Vec<u8>, HeadError> {
    if content_length == 0 {
        prefetched.clear();
        return Ok(Vec::new());
    }
    let mut body = Vec::with_capacity(content_length);
    if !prefetched.is_empty() {
        let take = prefetched.len().min(content_length);
        body.extend_from_slice(&prefetched[..take]);
        prefetched.drain(0..take);
    }
    let mut chunk = [0u8; 4096];
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let read_len = remaining.min(chunk.len());
        let count = stream.read(&mut chunk[..read_len]).map_err(HeadError::Io)?;
        if count == 0 {
            return Err(HeadError::BadRequest(
                "connection closed before request body completed".to_string(),
            ));
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Ok(body)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn write_response<S: Write>(stream: &mut S, response: &HttpResponse) -> io::Result<()> {
    write_response_with_body(stream, response, true)
}

/// Writes a response, optionally suppressing the body (for HEAD requests)
/// while preserving the GET Content-Length.
pub fn write_response_with_body<S: Write>(
    stream: &mut S,
    response: &HttpResponse,
    include_body: bool,
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        status_reason(response.status)
    );
    let has_content_type = response
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    if !has_content_type {
        head.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in &response.headers {
        if value.contains(['\r', '\n']) || name.contains(['\r', '\n', ':']) {
            continue;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    // Deliberately no CORS headers, ever.
    let has_cache_control = response
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("cache-control"));
    if !has_cache_control {
        head.push_str("Cache-Control: no-store\r\n");
    }
    head.push_str("X-Content-Type-Options: nosniff\r\n");
    head.push_str(&format!("Content-Length: {}\r\n", response.body.len()));
    head.push_str("Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    if include_body {
        stream.write_all(&response.body)?;
    }
    stream.flush()
}

/// Writes the SSE response headers. The connection stays open until the
/// caller finishes streaming events.
pub fn write_sse_headers<S: Write>(stream: &mut S) -> io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\n\
          Content-Type: text/event-stream\r\n\
          Cache-Control: no-cache\r\n\
          X-Accel-Buffering: no\r\n\
          X-Content-Type-Options: nosniff\r\n\
          Connection: close\r\n\r\n",
    )?;
    stream.flush()
}

pub fn write_sse_event<S: Write>(
    stream: &mut S,
    id: u64,
    event_type: &str,
    data: &Value,
) -> io::Result<()> {
    let payload =
        serde_json::to_string(data).unwrap_or_else(|_| "{\"error\":\"encode\"}".to_string());
    stream.write_all(format!("id: {id}\nevent: {event_type}\ndata: {payload}\n\n").as_bytes())?;
    stream.flush()
}

pub fn write_sse_comment<S: Write>(stream: &mut S, comment: &str) -> io::Result<()> {
    stream.write_all(format!(": {comment}\n\n").as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_request_and_prefetched_body() {
        let raw = b"POST /api/v1/launch HTTP/1.1\r\nHost: localhost:1234\r\nContent-Type: application/json\r\nContent-Length: 5\r\n\r\n{\"a\"}trailing";
        let mut cursor = std::io::Cursor::new(raw.as_slice());
        let (head, mut prefetched) = read_head(&mut cursor).unwrap();
        assert_eq!(head.method, "POST");
        assert_eq!(head.path, "/api/v1/launch");
        assert_eq!(head.header("host"), Some("localhost:1234"));
        assert_eq!(head.content_length, 5);
        assert_eq!(prefetched, b"{\"a\"}trailing");
        let body = read_body(&mut cursor, &mut prefetched, 5).unwrap();
        assert_eq!(body, b"{\"a\"}");
    }

    #[test]
    fn rejects_duplicate_and_unsafe_headers_and_traversal() {
        for raw in [
            b"GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n".as_slice(),
            b"GET /../etc HTTP/1.1\r\nHost: a\r\n\r\n".as_slice(),
            b"GET / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n".as_slice(),
            b"GET / HTTP/1.1\r\nHost: a\r\nContent-Length: nope\r\n\r\n".as_slice(),
        ] {
            let mut cursor = std::io::Cursor::new(raw);
            assert!(
                read_head(&mut cursor).is_err(),
                "expected reject for {:?}",
                String::from_utf8_lossy(raw)
            );
        }
    }
}
