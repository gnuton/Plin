//! Download transports: a strict real HTTPS transport (ureq + rustls with
//! manual redirects disabled) and test-only fixture transports.
//!
//! Guards always run before a transport is called: the transport receives the
//! already validated URL and resolved socket addresses. Redirects are handled
//! by the downloader so every hop is revalidated before the next request.

use std::collections::HashMap;
use std::io::{self, Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use url::Url;

use crate::error::FeedError;

/// A validated GET request handed to a transport.
#[derive(Debug, Clone)]
pub struct TransportRequest {
    pub url: Url,
    pub resolved_addrs: Vec<SocketAddr>,
}

/// A streaming HTTP response returned by a transport.
pub struct TransportResponse {
    pub status: u16,
    pub location: Option<String>,
    pub content_length: Option<u64>,
    pub body: Box<dyn Read>,
}

impl TransportResponse {
    pub fn new(status: u16, body: Box<dyn Read>) -> Self {
        Self {
            status,
            location: None,
            content_length: None,
            body,
        }
    }
}

/// Transport abstraction used by the guarded downloader.
pub trait Transport {
    fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError>;
}

/// Production HTTPS transport backed by ureq + rustls (webpki roots).
///
/// Redirects are disabled in the agent because the downloader follows and
/// validates each hop manually. The agent's resolver returns only the
/// addresses already checked by the network guard, preventing DNS rebinding.
#[derive(Debug, Default, Clone, Copy)]
pub struct HttpsTransport;

impl HttpsTransport {
    pub fn new() -> Self {
        Self
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

impl Transport for HttpsTransport {
    fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError> {
        if request.url.scheme() != "https" {
            return Err(FeedError::NonHttpsUrl {
                url: request.url.to_string(),
            });
        }
        if request.resolved_addrs.is_empty() {
            return Err(FeedError::Transport {
                message: "no prevalidated addresses supplied to HTTPS transport".to_string(),
            });
        }
        let addresses = request.resolved_addrs.clone();
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(CONNECT_TIMEOUT)
            .timeout_read(READ_TIMEOUT)
            .timeout_write(WRITE_TIMEOUT)
            .user_agent(concat!("Plin/", env!("CARGO_PKG_VERSION")))
            .resolver(move |_host: &str| -> io::Result<Vec<SocketAddr>> { Ok(addresses.clone()) })
            .build();
        let response = match agent.get(request.url.as_str()).call() {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(error) => {
                return Err(FeedError::Transport {
                    message: error.to_string(),
                })
            }
        };
        let status = response.status();
        let location = response.header("location").map(ToOwned::to_owned);
        let content_length = match response.header("content-length") {
            Some(value) => {
                Some(
                    value
                        .parse::<u64>()
                        .map_err(|error| FeedError::MalformedHeader {
                            header: "content-length".to_string(),
                            reason: error.to_string(),
                        })?,
                )
            }
            None => None,
        };
        let body = response.into_reader();
        Ok(TransportResponse {
            status,
            location,
            content_length,
            body,
        })
    }
}

/// Scripted in-memory reply for [`FixtureTransport`].
#[derive(Debug, Clone)]
pub struct FixtureReply {
    pub status: u16,
    pub location: Option<String>,
    pub content_length: Option<u64>,
    pub body: Vec<u8>,
}

impl FixtureReply {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        let content_length = Some(body.len() as u64);
        Self {
            status: 200,
            location: None,
            content_length,
            body,
        }
    }

    pub fn redirect(status: u16, location: impl Into<String>) -> Self {
        Self {
            status,
            location: Some(location.into()),
            content_length: Some(0),
            body: Vec::new(),
        }
    }

    pub fn with_content_length(mut self, content_length: Option<u64>) -> Self {
        self.content_length = content_length;
        self
    }

    pub fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }
}

/// Deterministic injected transport for tests. Never touches the network.
#[derive(Debug, Default, Clone)]
pub struct FixtureTransport {
    replies: HashMap<String, FixtureReply>,
}

impl FixtureTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, url: &str, reply: FixtureReply) -> &mut Self {
        let key = Url::parse(url)
            .map(|mut parsed| {
                parsed.set_fragment(None);
                parsed.to_string()
            })
            .unwrap_or_else(|_| url.to_string());
        self.replies.insert(key, reply);
        self
    }

    pub fn with_reply(mut self, url: &str, reply: FixtureReply) -> Self {
        self.insert(url, reply);
        self
    }

    pub fn fetch_count(&self) -> usize {
        self.replies.len()
    }
}

impl Transport for FixtureTransport {
    fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError> {
        let mut key = request.url.clone();
        key.set_fragment(None);
        let Some(reply) = self.replies.get(key.as_str()) else {
            return Err(FeedError::Transport {
                message: format!("no fixture response configured for {key}"),
            });
        };
        Ok(TransportResponse {
            status: reply.status,
            location: reply.location.clone(),
            content_length: reply.content_length,
            body: Box::new(Cursor::new(reply.body.clone())),
        })
    }
}

/// Test-only HTTP/1.1 transport that connects only to loopback addresses.
/// Used by local loopback fixture-server tests; never exposed by the CLI.
#[derive(Debug, Default, Clone, Copy)]
pub struct TestLoopbackTransport;

impl TestLoopbackTransport {
    pub fn new() -> Self {
        Self
    }
}

impl Transport for TestLoopbackTransport {
    fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError> {
        if request.url.scheme() != "http" {
            return Err(FeedError::Transport {
                message: "test loopback transport only supports http://".to_string(),
            });
        }
        let Some(address) = request
            .resolved_addrs
            .iter()
            .copied()
            .find(|address| address.ip().is_loopback())
        else {
            return Err(FeedError::Transport {
                message: "test loopback transport requires a validated loopback address"
                    .to_string(),
            });
        };
        let mut stream =
            TcpStream::connect_timeout(&address, Duration::from_secs(5)).map_err(|source| {
                FeedError::Transport {
                    message: format!("loopback connect failed: {source}"),
                }
            })?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let mut path = request.url.path().to_string();
        if path.is_empty() {
            path.push('/');
        }
        if let Some(query) = request.url.query() {
            path.push('?');
            path.push_str(query);
        }
        let host = request.url.host_str().unwrap_or("127.0.0.1");
        let host_header = match request.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        };
        let request_bytes = format!(
            "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: plin-test\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(request_bytes.as_bytes())
            .map_err(|source| FeedError::Transport {
                message: format!("loopback request write failed: {source}"),
            })?;
        let mut header_bytes = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            if header_bytes.len() > 64 * 1024 {
                return Err(FeedError::Transport {
                    message: "loopback response headers too large".to_string(),
                });
            }
            match stream.read(&mut byte) {
                Ok(1) => {
                    header_bytes.push(byte[0]);
                    if header_bytes.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                Ok(_) => {
                    return Err(FeedError::Transport {
                        message: "loopback response ended before headers completed".to_string(),
                    })
                }
                Err(source) => {
                    return Err(FeedError::Transport {
                        message: format!("loopback response read failed: {source}"),
                    })
                }
            }
        }
        let header_text = String::from_utf8(header_bytes).map_err(|_| FeedError::Transport {
            message: "loopback response headers are not UTF-8".to_string(),
        })?;
        let mut lines = header_text.split("\r\n");
        let status_line = lines.next().unwrap_or_default();
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u16>().ok())
            .ok_or_else(|| FeedError::Transport {
                message: "malformed loopback status line".to_string(),
            })?;
        let mut location = None;
        let mut content_length = None;
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let Some((name, value)) = line.split_once(':') else {
                return Err(FeedError::Transport {
                    message: "malformed loopback response header".to_string(),
                });
            };
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            match name.as_str() {
                "location" => location = Some(value.to_string()),
                "content-length" => {
                    let parsed =
                        value
                            .parse::<u64>()
                            .map_err(|error| FeedError::MalformedHeader {
                                header: "content-length".to_string(),
                                reason: error.to_string(),
                            })?;
                    content_length = Some(parsed);
                }
                "transfer-encoding" if value.eq_ignore_ascii_case("chunked") => {
                    return Err(FeedError::Transport {
                        message:
                            "chunked responses are not supported by the test loopback transport"
                                .to_string(),
                    });
                }
                _ => {}
            }
        }
        Ok(TransportResponse {
            status,
            location,
            content_length,
            body: Box::new(LoopbackBodyReader {
                stream,
                remaining: content_length,
            }),
        })
    }
}

struct LoopbackBodyReader {
    stream: TcpStream,
    remaining: Option<u64>,
}

impl Read for LoopbackBodyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(remaining) = &mut self.remaining {
            if *remaining == 0 {
                return Ok(0);
            }
            let limit = (*remaining).min(buf.len() as u64) as usize;
            let read = self.stream.read(&mut buf[..limit])?;
            *remaining -= read as u64;
            Ok(read)
        } else {
            self.stream.read(buf)
        }
    }
}
