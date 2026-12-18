//! Network policy, URL/host/IP guards, and payload filename allowlists.
//!
//! The production policy requires HTTPS, rejects credential-bearing URLs,
//! enforces the denied-host list, and rejects every non-public IP range. The
//! explicitly named [`NetworkPolicy::test_fixture_loopback`] constructor is a
//! test-only API that permits `http://` loopback fixture servers; it is never
//! exposed through CLI flags or environment variables.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

use url::{Host, Url};

use crate::error::FeedError;

/// Host suffix denylist: VPUniverse, VPForums, and unlicensed metadata/media
/// sources. Matching is case-insensitive, boundary-aware suffix matching after
/// trailing-dot removal and IDNA/punycode normalization.
pub const DENIED_HOST_SUFFIXES: &[&str] = &[
    "vpuniverse.com",
    "vpforums.com",
    "vpforums.org",
    "vpinmediadb.net",
    "vpinmediadb.com",
    "vpinmediadb.org",
    "vpinmediadb.io",
    "vpsdb.com",
    "vpsdb.net",
    "vpsdb.org",
    "vpsdb.io",
    "vpinplay.com",
    "vpinplay.net",
    "vpinplay.io",
];

/// Exact DNS label matches for the same denied sources, covering alternate
/// TLDs and subdomains after punycode normalization.
pub const DENIED_HOST_LABELS: &[&str] =
    &["vpuniverse", "vpforums", "vpinmediadb", "vpsdb", "vpinplay"];

/// Network policy applied to manifest URLs and every download hop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkPolicy {
    allow_test_loopback_http: bool,
}

impl NetworkPolicy {
    /// Strict production policy: HTTPS only, public IPs only.
    pub const fn production() -> Self {
        Self {
            allow_test_loopback_http: false,
        }
    }

    /// Test-only policy that additionally allows HTTP on loopback fixture
    /// servers. Never use from production code or expose through the CLI.
    pub const fn test_fixture_loopback() -> Self {
        Self {
            allow_test_loopback_http: true,
        }
    }

    pub const fn allows_loopback_fixture(&self) -> bool {
        self.allow_test_loopback_http
    }
}

/// Role of a URL in manifest validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlRole {
    /// License, evidence, or source URL (no payload filename requirement).
    Reference,
    /// Download URL whose basename must be an allowed `.vpx` file.
    Download,
}

/// Kind of allowlisted payload file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadKind {
    /// Visual Pinball table file (`.vpx`).
    Vpx,
    /// Text/metadata sidecar (`.txt`, `.md`, `.json`, `.toml`, `.ini`).
    Sidecar,
}

impl PayloadKind {
    pub const fn is_vpx(self) -> bool {
        matches!(self, Self::Vpx)
    }
}

/// Resolves hostnames to IP addresses. Download guards validate every returned
/// address before use and inject the validated addresses into the transport.
pub trait HostResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, FeedError>;
}

/// Default system resolver using `std::net::ToSocketAddrs`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemResolver;

impl HostResolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, FeedError> {
        let iter = (host, port)
            .to_socket_addrs()
            .map_err(|error| FeedError::DnsResolution {
                host: host.to_string(),
                reason: error.to_string(),
            })?;
        let mut seen = HashSet::new();
        let mut addresses = Vec::new();
        for address in iter {
            let ip = address.ip();
            if seen.insert(ip) {
                addresses.push(ip);
            }
        }
        if addresses.is_empty() {
            return Err(FeedError::DnsResolution {
                host: host.to_string(),
                reason: "no addresses returned".to_string(),
            });
        }
        Ok(addresses)
    }
}

/// Deterministic in-memory resolver for fixture tests.
#[derive(Debug, Default, Clone)]
pub struct StaticResolver {
    hosts: HashMap<String, Vec<IpAddr>>,
}

impl StaticResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, host: &str, addresses: impl IntoIterator<Item = IpAddr>) -> &mut Self {
        let normalized = normalize_host(host).unwrap_or_else(|_| host.to_ascii_lowercase());
        self.hosts
            .insert(normalized, addresses.into_iter().collect());
        self
    }

    pub fn with_host(mut self, host: &str, addresses: impl IntoIterator<Item = IpAddr>) -> Self {
        self.insert(host, addresses);
        self
    }
}

impl HostResolver for StaticResolver {
    fn resolve(&self, host: &str, _port: u16) -> Result<Vec<IpAddr>, FeedError> {
        let normalized = normalize_host(host)?;
        self.hosts
            .get(&normalized)
            .cloned()
            .ok_or_else(|| FeedError::DnsResolution {
                host: normalized,
                reason: "no fixture resolution configured".to_string(),
            })
    }
}

/// Normalizes a hostname to lowercase ASCII (punycode for IDNs) with trailing
/// dots removed. IP literals normalize to their canonical textual form.
pub fn normalize_host(host: &str) -> Result<String, FeedError> {
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() {
        return Err(FeedError::UrlRejected {
            url: host.to_string(),
            reason: "host is empty".to_string(),
        });
    }
    if trimmed
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(FeedError::UrlRejected {
            url: host.to_string(),
            reason: "host contains whitespace or control characters".to_string(),
        });
    }
    match Host::parse(trimmed) {
        Ok(Host::Domain(domain)) => {
            let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
            if normalized.is_empty() {
                return Err(FeedError::UrlRejected {
                    url: host.to_string(),
                    reason: "host is empty".to_string(),
                });
            }
            Ok(normalized)
        }
        Ok(Host::Ipv4(address)) => Ok(address.to_string()),
        Ok(Host::Ipv6(address)) => Ok(address.to_string()),
        Err(error) => Err(FeedError::UrlRejected {
            url: host.to_string(),
            reason: format!("invalid host: {error}"),
        }),
    }
}

/// Returns the denial reason if `host` matches the denylist by suffix or by
/// exact DNS label.
pub fn denied_host_reason(host: &str) -> Option<&'static str> {
    let normalized = normalize_host(host).ok()?;
    if normalized.parse::<IpAddr>().is_ok() {
        return None;
    }
    if let Some(suffix) = DENIED_HOST_SUFFIXES
        .iter()
        .find(|suffix| normalized == **suffix || normalized.ends_with(&format!(".{suffix}")))
    {
        return Some(suffix);
    }
    if let Some(label) = normalized
        .split('.')
        .find(|label| DENIED_HOST_LABELS.iter().any(|denied| denied == label))
    {
        return DENIED_HOST_LABELS
            .iter()
            .copied()
            .find(|denied| *denied == label);
    }
    None
}

/// Returns true for globally routable unicast IP addresses. Loopback, private,
/// link-local, CGNAT, documentation, benchmarking, multicast, broadcast,
/// unspecified, reserved, IPv6 ULA/link-local, and IPv4-mapped non-public
/// addresses are rejected.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => is_public_ipv6(address),
    }
}

fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let [a, b, c, _d] = address.octets();
    if a == 0 {
        return false; // 0.0.0.0/8 unspecified/current network
    }
    if a == 10 {
        return false; // 10.0.0.0/8 private
    }
    if a == 100 && (64..=127).contains(&b) {
        return false; // 100.64.0.0/10 CGNAT
    }
    if a == 127 {
        return false; // 127.0.0.0/8 loopback
    }
    if a == 169 && b == 254 {
        return false; // 169.254.0.0/16 link-local (cloud metadata)
    }
    if a == 172 && (16..=31).contains(&b) {
        return false; // 172.16.0.0/12 private
    }
    if a == 192 && b == 0 && c == 0 {
        return false; // 192.0.0.0/24 IETF protocol assignments / reserved
    }
    if a == 192 && b == 0 && c == 2 {
        return false; // 192.0.2.0/24 TEST-NET-1
    }
    if a == 192 && b == 88 && c == 99 {
        return false; // 192.88.99.0/24 deprecated 6to4 relay
    }
    if a == 192 && b == 168 {
        return false; // 192.168.0.0/16 private
    }
    if a == 192 && b == 31 && c == 196 {
        return false; // 192.31.196.0/24 AS112
    }
    if a == 192 && b == 52 && c == 193 {
        return false; // 192.52.193.0/24 AMT
    }
    if a == 192 && b == 175 && c == 48 {
        return false; // 192.175.48.0/24 direct delegation AS112
    }
    if a == 198 && (b == 18 || b == 19) {
        return false; // 198.18.0.0/15 benchmarking
    }
    if a == 198 && b == 51 && c == 100 {
        return false; // 198.51.100.0/24 TEST-NET-2
    }
    if a == 203 && b == 0 && c == 113 {
        return false; // 203.0.113.0/24 TEST-NET-3
    }
    if a >= 224 {
        return false; // multicast 224/4, reserved 240/4, broadcast 255.255.255.255
    }
    true
}

fn is_public_ipv6(address: Ipv6Addr) -> bool {
    if address.is_unspecified() || address.is_loopback() || address.is_multicast() {
        return false;
    }
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let segments = address.segments();
    // IPv4-compatible ::a.b.c.d and other ::/96 addresses.
    if segments[0..6].iter().all(|segment| *segment == 0) {
        return false;
    }
    // Unique local fc00::/7.
    if (segments[0] & 0xfe00) == 0xfc00 {
        return false;
    }
    // Link-local fe80::/10 and deprecated site-local fec0::/10.
    if (segments[0] & 0xffc0) == 0xfe80 || (segments[0] & 0xffc0) == 0xfec0 {
        return false;
    }
    // Documentation 2001:db8::/32.
    if segments[0] == 0x2001 && segments[1] == 0x0db8 {
        return false;
    }
    // Benchmarking 2001:2::/48.
    if segments[0] == 0x2001 && segments[1] == 0x0002 && segments[2] == 0 {
        return false;
    }
    // Discard-only 100::/64.
    if segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0 {
        return false;
    }
    // Teredo 2001::/32, ORCHID 2001:10::/28 and ORCHIDv2 2001:20::/28,
    // 6to4 2002::/16, NAT64 64:ff9b::/96, and documentation 3fff::/20.
    if segments[0] == 0x2001 && segments[1] == 0 {
        return false;
    }
    if segments[0] == 0x2001 && (segments[1] & 0xfff0) == 0x0010 {
        return false;
    }
    if segments[0] == 0x2001 && (segments[1] & 0xfff0) == 0x0020 {
        return false;
    }
    if segments[0] == 0x2002 {
        return false;
    }
    if segments[0] == 0x0064 && segments[1] == 0xff9b {
        return false;
    }
    if segments[0] == 0x3fff && (segments[1] & 0xf000) == 0 {
        return false;
    }
    true
}

fn validate_literal_or_policy_ip(
    host: &str,
    ip: IpAddr,
    scheme: &str,
    policy: &NetworkPolicy,
) -> Result<(), FeedError> {
    if is_public_ip(ip) {
        return Ok(());
    }
    if policy.allow_test_loopback_http && ip.is_loopback() {
        // Loopback is only reachable through test fixture policy. HTTP is
        // permitted there; HTTPS loopback is also harmless for tests.
        let _ = scheme;
        return Ok(());
    }
    Err(FeedError::NonPublicAddress {
        host: host.to_string(),
        address: ip.to_string(),
    })
}

fn url_host_normalized(url: &Url) -> Result<(String, Option<IpAddr>), FeedError> {
    match url.host() {
        Some(Host::Ipv4(address)) => {
            let ip = IpAddr::V4(address);
            Ok((ip.to_string(), Some(ip)))
        }
        Some(Host::Ipv6(address)) => {
            let ip = IpAddr::V6(address);
            Ok((ip.to_string(), Some(ip)))
        }
        Some(Host::Domain(domain)) => Ok((normalize_host(domain)?, None)),
        None => Err(FeedError::UrlRejected {
            url: url.to_string(),
            reason: "missing host".to_string(),
        }),
    }
}

fn raw_authority_contains_at(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return false;
    };
    if scheme.is_empty() {
        return false;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[..authority_end].contains('@')
}

fn raw_path(raw: &str) -> Option<&str> {
    let (_, rest) = raw.split_once("://")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if rest[authority_end..].starts_with('/') {
        let after_authority = &rest[authority_end..];
        let end = after_authority
            .find(['?', '#'])
            .unwrap_or(after_authority.len());
        Some(&after_authority[..end])
    } else {
        Some("")
    }
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("truncated percent-escape".to_string());
            }
            let high =
                hex_value(bytes[index + 1]).ok_or_else(|| "invalid percent-escape".to_string())?;
            let low =
                hex_value(bytes[index + 2]).ok_or_else(|| "invalid percent-escape".to_string())?;
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).map_err(|_| "percent-decoded path is not UTF-8".to_string())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn validate_raw_path(raw: &str, reject_dot_segments: bool) -> Result<String, FeedError> {
    let path = raw_path(raw).ok_or_else(|| FeedError::UrlRejected {
        url: raw.to_string(),
        reason: "URL is missing a scheme and authority".to_string(),
    })?;
    if path.is_empty() {
        return Ok(String::new());
    }
    if path.contains('\\') {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL path contains a backslash".to_string(),
        });
    }
    let decoded = percent_decode(path).map_err(|reason| FeedError::UrlRejected {
        url: raw.to_string(),
        reason,
    })?;
    if decoded
        .chars()
        .any(|character| character.is_control() || character == '\\')
    {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL path contains control characters or backslashes".to_string(),
        });
    }
    for raw_segment in path.split('/') {
        let decoded_segment =
            percent_decode(raw_segment).map_err(|reason| FeedError::UrlRejected {
                url: raw.to_string(),
                reason,
            })?;
        if decoded_segment.contains('/') || decoded_segment.contains('\\') {
            return Err(FeedError::UrlRejected {
                url: raw.to_string(),
                reason: "URL path contains an encoded path separator".to_string(),
            });
        }
        if reject_dot_segments && (decoded_segment == "." || decoded_segment == "..") {
            return Err(FeedError::UrlRejected {
                url: raw.to_string(),
                reason: "URL path contains `.` or `..` traversal segments".to_string(),
            });
        }
    }
    if decoded.contains('\0') {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL path contains a NUL byte".to_string(),
        });
    }
    Ok(decoded)
}

fn validate_raw_string(raw: &str) -> Result<(), FeedError> {
    if raw.is_empty() {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL is empty".to_string(),
        });
    }
    if raw
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL contains whitespace or control characters".to_string(),
        });
    }
    if raw.contains('\\') {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL contains a backslash".to_string(),
        });
    }
    if raw_authority_contains_at(raw) {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URLs must not contain userinfo or credentials".to_string(),
        });
    }
    Ok(())
}

/// Validates URL syntax, scheme, credentials, host denylist, and literal IP
/// policy. Does not perform DNS or require a payload filename.
pub fn validate_url_syntax(
    raw: &str,
    policy: &NetworkPolicy,
    _role: UrlRole,
) -> Result<Url, FeedError> {
    validate_raw_string(raw)?;
    let url = Url::parse(raw).map_err(|error| FeedError::UrlRejected {
        url: raw.to_string(),
        reason: error.to_string(),
    })?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URLs must not contain userinfo or credentials".to_string(),
        });
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            if !policy.allow_test_loopback_http {
                return Err(FeedError::NonHttpsUrl {
                    url: raw.to_string(),
                });
            }
        }
        scheme => {
            return Err(FeedError::UnsupportedScheme {
                scheme: scheme.to_string(),
            })
        }
    }
    let (host, literal_ip) = url_host_normalized(&url)?;
    if let Some(reason) = denied_host_reason(&host) {
        return Err(FeedError::HostDenied {
            host,
            reason: reason.to_string(),
        });
    }
    if let Some(ip) = literal_ip {
        validate_literal_or_policy_ip(&host, ip, url.scheme(), policy)?;
    }
    Ok(url)
}

/// Validates a manifest reference URL (license/evidence/source).
pub fn validate_reference_url(raw: &str, policy: &NetworkPolicy) -> Result<Url, FeedError> {
    validate_url_syntax(raw, policy, UrlRole::Reference)
}

fn validate_payload_url_for_kind(
    raw: &str,
    policy: &NetworkPolicy,
    expected: PayloadKind,
) -> Result<Url, FeedError> {
    let mut url = validate_url_syntax(raw, policy, UrlRole::Download)?;
    let decoded_path = validate_raw_path(raw, true)?;
    let basename = decoded_path
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "download URL has no path basename".to_string(),
        })?;
    let kind = validate_payload_filename(basename)?;
    if kind != expected {
        let reason = match expected {
            PayloadKind::Vpx => "download URL must name a `.vpx` table payload",
            PayloadKind::Sidecar => "sidecar URL must name an allowlisted text/metadata sidecar",
        };
        return Err(FeedError::PayloadFilenameRejected {
            name: basename.to_string(),
            reason: reason.to_string(),
        });
    }
    url.set_fragment(None);
    Ok(url)
}

/// Validates a manifest download URL, rejects unsafe/traversal paths, and
/// requires the basename to be an allowlisted `.vpx` file. Returns a URL with
/// any fragment stripped.
pub fn validate_download_url(raw: &str, policy: &NetworkPolicy) -> Result<Url, FeedError> {
    validate_payload_url_for_kind(raw, policy, PayloadKind::Vpx)
}

/// Validates a sidecar download URL against the text/metadata sidecar
/// allowlist. Returns a URL with any fragment stripped.
pub fn validate_sidecar_url(raw: &str, policy: &NetworkPolicy) -> Result<Url, FeedError> {
    validate_payload_url_for_kind(raw, policy, PayloadKind::Sidecar)
}

fn payload_filename_for_kind(raw: &str, expected: PayloadKind) -> Result<String, FeedError> {
    let decoded_path = validate_raw_path(raw, true)?;
    let basename = decoded_path
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "download URL has no path basename".to_string(),
        })?;
    let kind = validate_payload_filename(basename)?;
    if kind != expected {
        return Err(FeedError::PayloadFilenameRejected {
            name: basename.to_string(),
            reason: "payload kind does not match the URL basename".to_string(),
        });
    }
    Ok(basename.to_string())
}

/// Validates a redirect Location URL: same scheme/host/IP policy and path
/// traversal guards as download URLs, without requiring a `.vpx` basename
/// (CDN redirect targets may use opaque paths). Returns a fragment-stripped URL.
pub fn validate_redirect_url(raw: &str, policy: &NetworkPolicy) -> Result<Url, FeedError> {
    let mut url = validate_url_syntax(raw, policy, UrlRole::Download)?;
    let _ = validate_raw_path(raw, true)?;
    url.set_fragment(None);
    Ok(url)
}

/// Rejects non-HTTP(S) schemes explicitly before URL parsing.
pub fn validate_http_scheme(raw: &str) -> Result<(), FeedError> {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(())
    } else if let Some((scheme, _)) = raw.split_once(':') {
        if scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        }) && !scheme.is_empty()
        {
            Err(FeedError::UnsupportedScheme {
                scheme: scheme.to_ascii_lowercase(),
            })
        } else {
            Err(FeedError::UrlRejected {
                url: raw.to_string(),
                reason: "malformed URL".to_string(),
            })
        }
    } else {
        Err(FeedError::UrlRejected {
            url: raw.to_string(),
            reason: "URL is missing a scheme".to_string(),
        })
    }
}

/// Parses and validates a payload basename against the allowlist.
///
/// Allowed: `.vpx` tables and `.txt`, `.md`, `.json`, `.toml`, `.ini`
/// sidecars, with an ASCII-safe basename and no double extension. Archives,
/// executable/script extensions, hidden files, separators, and control
/// characters are rejected.
pub fn validate_payload_filename(name: &str) -> Result<PayloadKind, FeedError> {
    let reject = |reason: &str| FeedError::PayloadFilenameRejected {
        name: name.to_string(),
        reason: reason.to_string(),
    };
    if name.is_empty() {
        return Err(reject("must not be empty"));
    }
    if name.len() > 200 {
        return Err(reject("must be at most 200 bytes"));
    }
    if name.starts_with('.') {
        return Err(reject("must not start with a dot"));
    }
    if name.contains("..") {
        return Err(reject("must not contain `..`"));
    }
    if !name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        return Err(reject("must start with an ASCII letter or digit"));
    }
    if !name
        .as_bytes()
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(reject(
            "may contain only ASCII letters, digits, `.`, `_`, and `-`",
        ));
    }
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return Err(reject("missing file extension"));
    };
    if stem.is_empty() {
        return Err(reject("missing filename stem"));
    }
    let extension = extension.to_ascii_lowercase();
    const DOUBLE_EXTENSION_SUFFIXES: &[&str] = &[
        "vpx", "vpxz", "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "exe", "sh", "bat",
        "vbs", "cmd", "com", "msi", "ps1", "scr", "js", "jar", "txt", "md", "json", "toml", "ini",
    ];
    let stem_lower = stem.to_ascii_lowercase();
    if DOUBLE_EXTENSION_SUFFIXES
        .iter()
        .any(|suffix| stem_lower.ends_with(&format!(".{suffix}")))
    {
        return Err(reject("double extensions are not allowed"));
    }
    match extension.as_str() {
        "vpx" => Ok(PayloadKind::Vpx),
        "txt" | "md" | "json" | "toml" | "ini" => Ok(PayloadKind::Sidecar),
        _ => Err(reject(
            "extension is not in the allowlist (.vpx, .txt, .md, .json, .toml, .ini); archives, executables, and scripts are rejected",
        )),
    }
}

/// Extracts and validates the basename of a download URL for `.vpx` payloads.
pub fn download_filename_from_url(raw: &str) -> Result<String, FeedError> {
    payload_filename_for_kind(raw, PayloadKind::Vpx)
}

/// Extracts and validates the basename of a sidecar URL.
pub fn sidecar_filename_from_url(raw: &str) -> Result<String, FeedError> {
    payload_filename_for_kind(raw, PayloadKind::Sidecar)
}

/// Resolves the URL host, validates every returned address against the
/// public-IP policy, and returns validated socket addresses for the transport.
pub fn resolve_and_validate_url(
    url: &Url,
    policy: &NetworkPolicy,
    resolver: &dyn HostResolver,
) -> Result<Vec<SocketAddr>, FeedError> {
    let (host, literal_ip) = url_host_normalized(url)?;
    if let Some(reason) = denied_host_reason(&host) {
        return Err(FeedError::HostDenied {
            host,
            reason: reason.to_string(),
        });
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| FeedError::UrlRejected {
            url: url.to_string(),
            reason: "URL has no usable port".to_string(),
        })?;
    let addresses: Vec<IpAddr> = if let Some(ip) = literal_ip {
        vec![ip]
    } else {
        resolver.resolve(&host, port)?
    };
    if addresses.is_empty() {
        return Err(FeedError::DnsResolution {
            host,
            reason: "no addresses returned".to_string(),
        });
    }
    let mut validated = Vec::with_capacity(addresses.len());
    let mut all_loopback = true;
    for ip in addresses {
        if !ip.is_loopback() {
            all_loopback = false;
        }
        validate_literal_or_policy_ip(&host, ip, url.scheme(), policy)?;
        validated.push(SocketAddr::new(ip, port));
    }
    if url.scheme() == "http" && !(policy.allow_test_loopback_http && all_loopback) {
        return Err(FeedError::NonHttpsUrl {
            url: url.to_string(),
        });
    }
    Ok(validated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn production_requires_https_public_hosts() {
        let policy = NetworkPolicy::production();
        let url = validate_download_url("https://example.org/tables/demo-table-1.2.0.vpx", &policy)
            .unwrap();
        assert_eq!(url.fragment(), None);
        assert!(matches!(
            validate_download_url("http://example.org/demo.vpx", &policy),
            Err(FeedError::NonHttpsUrl { .. })
        ));
        assert!(matches!(
            validate_download_url("ftp://example.org/demo.vpx", &policy),
            Err(FeedError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            validate_download_url("file:///tmp/demo.vpx", &policy),
            Err(FeedError::UnsupportedScheme { .. })
        ));
    }

    #[test]
    fn denies_hosts_case_insensitively_with_subdomains_trailing_dot_and_idn() {
        let policy = NetworkPolicy::production();
        for raw in [
            "https://vpuniverse.com/demo.vpx",
            "https://WWW.VPUNIVERSE.COM./demo.vpx",
            "https://cdn.vpforums.org/demo.vpx",
            "https://media.vpinmediadb.net/demo.vpx",
            "https://api.vpsdb.io/demo.vpx",
            "https://vpinplay.com/demo.vpx",
            "https://ＶＰＵＮＩＶＥＲＳＥ．ＣＯＭ/demo.vpx",
        ] {
            let error = validate_download_url(raw, &policy).unwrap_err();
            assert!(
                matches!(error, FeedError::HostDenied { .. }),
                "{raw}: {error}"
            );
        }
        assert!(validate_download_url("https://example.org/demo.vpx", &policy).is_ok());
        assert!(validate_download_url("https://notvpuniverse.com/demo.vpx", &policy).is_ok());
    }

    #[test]
    fn rejects_credentials_control_characters_and_bad_urls() {
        let policy = NetworkPolicy::production();
        for raw in [
            "https://user:pass@example.org/demo.vpx",
            "https://@example.org/demo.vpx",
            "https://example.org/demo.vpx\n",
            "https://example.org/de mo.vpx",
            "not a url",
            "",
        ] {
            assert!(
                validate_download_url(raw, &policy).is_err(),
                "{raw:?} should fail"
            );
        }
    }

    #[test]
    fn payload_filename_allowlist_and_double_extension_rules() {
        assert_eq!(
            validate_payload_filename("demo-table-1.2.0.vpx").unwrap(),
            PayloadKind::Vpx
        );
        assert_eq!(
            validate_payload_filename("DEMO.VPX").unwrap(),
            PayloadKind::Vpx
        );
        for sidecar in [
            "notes.txt",
            "README.md",
            "meta.json",
            "table.toml",
            "info.ini",
        ] {
            assert_eq!(
                validate_payload_filename(sidecar).unwrap(),
                PayloadKind::Sidecar,
                "{sidecar}"
            );
        }
        for bad in [
            "demo.zip",
            "demo.vpxz",
            "demo.exe",
            "demo.sh",
            "demo.bat",
            "demo.vbs",
            "demo.ps1",
            "demo.tar.gz",
            "demo.7z",
            "demo.rar",
            "demo.bin",
            "demo",
            "demo.vpx.exe",
            "demo.exe.vpx",
            "demo.vpx.vpx",
            "demo.zip.vpx",
            ".hidden.vpx",
            "../demo.vpx",
            "dir/demo.vpx",
            "dir\\demo.vpx",
            "demo\x00.vpx",
            "demo name.vpx",
        ] {
            assert!(
                validate_payload_filename(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn download_url_rejects_traversal_encoded_separators_and_bad_extensions() {
        let policy = NetworkPolicy::production();
        for raw in [
            "https://example.org/a/../demo.vpx",
            "https://example.org/./demo.vpx",
            "https://example.org/%2e%2e/demo.vpx",
            "https://example.org/dir%2fdemo.vpx",
            "https://example.org/dir%5cdemo.vpx",
            "https://example.org/%2e%2e%2fdemo.vpx",
            "https://example.org/demo.vpx/",
            "https://example.org/demo.exe",
            "https://example.org/demo.zip",
            "https://example.org/demo.vpxz",
            "https://example.org/demo.tar.gz",
            "https://example.org/demo.vpx.exe",
            "https://example.org/demo.exe.vpx",
        ] {
            assert!(
                validate_download_url(raw, &policy).is_err(),
                "{raw} should be rejected"
            );
        }
    }

    #[test]
    fn strips_fragments_from_download_urls() {
        let policy = NetworkPolicy::production();
        let url = validate_download_url("https://example.org/demo.vpx#fragment", &policy).unwrap();
        assert_eq!(url.as_str(), "https://example.org/demo.vpx");
    }

    #[test]
    fn public_ip_classification_rejects_special_ranges() {
        let non_public = [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "fec0::1",
            "2001:db8::1",
            "2001:2::1",
            "100::1",
            "2001::1",
            "2002::1",
            "64:ff9b::1",
            "ff02::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::192.168.1.1",
        ];
        for raw in non_public {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!is_public_ip(ip), "{raw} should be non-public");
        }
        for raw in [
            "8.8.8.8",
            "93.184.216.34",
            "1.1.1.1",
            "2606:2800:220:1:248:1893:25c8:1946",
            "2001:4860:4860::8888",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_public_ip(ip), "{raw} should be public");
        }
    }

    #[test]
    fn literal_private_loopback_and_metadata_ips_are_rejected_production() {
        let policy = NetworkPolicy::production();
        for raw in [
            "https://127.0.0.1/demo.vpx",
            "https://[::1]/demo.vpx",
            "https://10.0.0.1/demo.vpx",
            "https://169.254.169.254/latest/demo.vpx",
            "https://[fe80::1]/demo.vpx",
            "https://[fd00:ec2::254]/demo.vpx",
        ] {
            assert!(
                validate_download_url(raw, &policy).is_err(),
                "{raw} should be rejected"
            );
        }
    }

    #[test]
    fn test_policy_allows_only_loopback_http_for_fixtures() {
        let policy = NetworkPolicy::test_fixture_loopback();
        let url = validate_download_url("http://127.0.0.1:8080/demo.vpx", &policy).unwrap();
        assert_eq!(url.scheme(), "http");
        let resolver = StaticResolver::new();
        let addrs = resolve_and_validate_url(&url, &policy, &resolver).unwrap();
        assert!(addrs.iter().all(|addr| addr.ip().is_loopback()));
        assert!(validate_download_url("http://example.org/demo.vpx", &policy).is_ok());
        assert!(resolve_and_validate_url(
            &Url::parse("http://example.org/demo.vpx").unwrap(),
            &policy,
            &StaticResolver::new()
                .with_host("example.org", [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))]),
        )
        .is_err());

        let production = NetworkPolicy::production();
        assert!(validate_download_url("http://127.0.0.1:8080/demo.vpx", &production).is_err());
    }

    #[test]
    fn resolver_rejects_any_non_public_address_in_answer_set() {
        let policy = NetworkPolicy::production();
        let url = Url::parse("https://tables.example/demo.vpx").unwrap();
        let resolver = StaticResolver::new().with_host(
            "tables.example",
            [
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
                IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            ],
        );
        let error = resolve_and_validate_url(&url, &policy, &resolver).unwrap_err();
        assert!(matches!(error, FeedError::NonPublicAddress { .. }));
        let empty = StaticResolver::new().with_host("tables.example", []);
        assert!(resolve_and_validate_url(&url, &policy, &empty).is_err());
        let missing = StaticResolver::new();
        assert!(resolve_and_validate_url(&url, &policy, &missing).is_err());
    }

    #[test]
    fn rejects_rebinding_to_private_and_accepts_public() {
        let policy = NetworkPolicy::production();
        let url = Url::parse("https://tables.example/demo.vpx").unwrap();
        let resolver = StaticResolver::new().with_host(
            "tables.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        );
        assert!(resolve_and_validate_url(&url, &policy, &resolver).is_ok());
        let private = StaticResolver::new()
            .with_host("tables.example", [IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3))]);
        assert!(matches!(
            resolve_and_validate_url(&url, &policy, &private),
            Err(FeedError::NonPublicAddress { .. })
        ));
    }

    #[test]
    fn redirect_url_rejects_non_http_schemes_and_traversal() {
        let policy = NetworkPolicy::production();
        for raw in [
            "ftp://example.org/next",
            "javascript:alert(1)",
            "data:text/plain,hello",
            "https://example.org/a/../next",
        ] {
            assert!(validate_redirect_url(raw, &policy).is_err(), "{raw}");
        }
        assert!(validate_redirect_url("https://example.org/blob/abc", &policy).is_ok());
    }
}
