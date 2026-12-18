//! Static web UI serving for `plind --web-dir`.
//!
//! The built Svelte control UI is served same-origin with the API. Serving is
//! restricted to an explicit allowlist (`index.html`, `/assets/*`, favicons),
//! rejects symlinks and encoded traversal, and never exposes directory
//! listings. The per-session bearer token is injected into the served index
//! placeholder only; static assets, API responses, and error pages never
//! contain it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::DaemonError;
use crate::http::HttpResponse;

/// Exact placeholder that must be present in the built `index.html`.
///
/// The daemon replaces this whole meta tag with the per-session token at
/// startup. A missing placeholder fails startup so the token can never be
/// accidentally omitted or left stale.
pub const SESSION_PLACEHOLDER: &str = r#"<meta name="plin-session" content="__PLIN_TOKEN__">"#;

/// Content-Security-Policy for the served SPA index. No inline scripts or
/// styles, no eval, no framing, no external origins, no form submissions.
pub const INDEX_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; media-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

/// Loaded static web root with the token-injected index document.
#[derive(Debug, Clone)]
pub struct StaticWeb {
    root: PathBuf,
    index: Vec<u8>,
}

impl StaticWeb {
    /// Validates `dir` at daemon startup and loads `index.html`.
    pub fn load(dir: &Path) -> Result<Self, DaemonError> {
        let requested = crate::util::absolutize_clean(dir)?;
        let metadata = fs::symlink_metadata(&requested).map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                DaemonError::invalid(
                    "web_dir_missing",
                    format!(
                        "web directory {} does not exist; build the control UI with `pnpm --dir web build` and pass `--web-dir web/dist`",
                        dir.display()
                    ),
                )
            } else {
                DaemonError::io(dir, source)
            }
        })?;
        if metadata.file_type().is_symlink() {
            return Err(DaemonError::forbidden(format!(
                "refusing symlinked web directory {}; pass a real directory such as web/dist",
                dir.display()
            )));
        }
        if !metadata.file_type().is_dir() {
            return Err(DaemonError::invalid(
                "invalid_web_dir",
                format!(
                    "web path {} is not a directory; pass the built control UI directory (for example web/dist)",
                    dir.display()
                ),
            ));
        }
        let root = fs::canonicalize(&requested).map_err(|source| DaemonError::io(dir, source))?;

        let index_path = root.join("index.html");
        let index_metadata = fs::symlink_metadata(&index_path).map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                DaemonError::invalid(
                    "web_index_missing",
                    format!(
                        "web directory {} does not contain index.html; build the control UI with `pnpm --dir web build`",
                        root.display()
                    ),
                )
            } else {
                DaemonError::io(&index_path, source)
            }
        })?;
        if index_metadata.file_type().is_symlink() {
            return Err(DaemonError::forbidden(format!(
                "refusing symlinked web index {}",
                index_path.display()
            )));
        }
        if !index_metadata.file_type().is_file() {
            return Err(DaemonError::invalid(
                "invalid_web_index",
                format!("web index {} is not a regular file", index_path.display()),
            ));
        }
        if index_metadata.len() > MAX_INDEX_BYTES {
            return Err(DaemonError::invalid(
                "invalid_web_index",
                format!(
                    "web index {} is larger than the {} byte limit",
                    index_path.display(),
                    MAX_INDEX_BYTES
                ),
            ));
        }
        let bytes = fs::read(&index_path).map_err(|source| DaemonError::io(&index_path, source))?;
        let text = String::from_utf8(bytes).map_err(|_| {
            DaemonError::invalid(
                "invalid_web_index",
                format!("web index {} is not valid UTF-8 HTML", index_path.display()),
            )
        })?;
        if !text.contains(SESSION_PLACEHOLDER) {
            return Err(DaemonError::invalid(
                "web_index_placeholder_missing",
                format!(
                    "web index {} is missing the required session placeholder `{SESSION_PLACEHOLDER}`; rebuild the control UI with `pnpm --dir web build`",
                    index_path.display()
                ),
            ));
        }
        Ok(Self {
            root,
            index: text.into_bytes(),
        })
    }

    /// Returns the canonical web root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Injects the per-session token into the placeholder meta tag. The token
    /// is HTML-attribute escaped; daemon tokens are hex so escaping is a
    /// defense-in-depth measure.
    pub fn inject_token(mut self, token: &str) -> Self {
        let escaped = escape_html_attribute(token);
        let replacement = format!(r#"<meta name="plin-session" content="{escaped}">"#);
        let text = String::from_utf8_lossy(&self.index).replace(SESSION_PLACEHOLDER, &replacement);
        self.index = text.into_bytes();
        self
    }

    /// Returns the token-injected index bytes. Callers must only serve these
    /// bytes from `/` or `/index.html` with the CSP/no-store headers below.
    pub fn index_bytes(&self) -> &[u8] {
        &self.index
    }

    /// Handles a non-API static request. Only GET and HEAD are allowed.
    pub fn handle(&self, method: &str, path: &str) -> HttpResponse {
        if method != "GET" && method != "HEAD" {
            let mut response = HttpResponse::error(
                405,
                "method_not_allowed",
                "static web assets support only GET and HEAD",
            );
            response
                .headers
                .push(("Allow".to_string(), "GET, HEAD".to_string()));
            return response;
        }
        match path {
            "/" | "/index.html" => self.index_response(),
            "/favicon.svg" | "/favicon.ico" => {
                let Some(name) = path.strip_prefix('/') else {
                    return static_not_found();
                };
                self.file_response(name, false)
            }
            _ => {
                let Some(relative) = path.strip_prefix("/assets/") else {
                    return static_not_found();
                };
                self.asset_response(relative)
            }
        }
    }

    fn index_response(&self) -> HttpResponse {
        let mut response = HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: self.index.clone(),
        };
        response.headers.push((
            "Content-Type".to_string(),
            "text/html; charset=utf-8".to_string(),
        ));
        response
            .headers
            .push(("Cache-Control".to_string(), "no-store".to_string()));
        response
            .headers
            .push(("Content-Security-Policy".to_string(), INDEX_CSP.to_string()));
        response
            .headers
            .push(("Referrer-Policy".to_string(), "no-referrer".to_string()));
        response
            .headers
            .push(("X-Frame-Options".to_string(), "DENY".to_string()));
        response.headers.push((
            "Cross-Origin-Resource-Policy".to_string(),
            "same-origin".to_string(),
        ));
        response
    }

    fn asset_response(&self, relative: &str) -> HttpResponse {
        if !is_safe_asset_relative_path(relative) {
            return static_not_found();
        }
        let Some(mime) = mime_for_name(relative) else {
            return static_not_found();
        };
        let cache = if is_fingerprinted(relative) {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        let full_relative = format!("assets/{relative}");
        self.file_response_with_mime(&full_relative, mime, cache)
    }

    fn file_response(&self, relative: &str, _hashed: bool) -> HttpResponse {
        if !is_safe_asset_relative_path(relative) {
            return static_not_found();
        }
        let Some(mime) = mime_for_name(relative) else {
            return static_not_found();
        };
        self.file_response_with_mime(relative, mime, "no-cache")
    }

    fn file_response_with_mime(&self, relative: &str, mime: &str, cache: &str) -> HttpResponse {
        let Some(bytes) = self.read_regular_file(relative) else {
            return static_not_found();
        };
        let mut response = HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: bytes,
        };
        response
            .headers
            .push(("Content-Type".to_string(), mime.to_string()));
        response
            .headers
            .push(("Cache-Control".to_string(), cache.to_string()));
        response
            .headers
            .push(("Referrer-Policy".to_string(), "no-referrer".to_string()));
        response.headers.push((
            "Cross-Origin-Resource-Policy".to_string(),
            "same-origin".to_string(),
        ));
        response
    }

    /// Reads a file under the canonical web root, rejecting symlinks in any
    /// component, non-regular files, and anything escaping the root.
    fn read_regular_file(&self, relative: &str) -> Option<Vec<u8>> {
        if !is_safe_asset_relative_path(relative) {
            return None;
        }
        let mut current = self.root.clone();
        let segments: Vec<&str> = relative.split('/').collect();
        for (index, segment) in segments.iter().enumerate() {
            if !is_safe_asset_segment(segment) {
                return None;
            }
            current.push(segment);
            let metadata = fs::symlink_metadata(&current).ok()?;
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                return None;
            }
            let last = index + 1 == segments.len();
            if last {
                if !file_type.is_file() || metadata.len() > MAX_ASSET_BYTES {
                    return None;
                }
            } else if !file_type.is_dir() {
                return None;
            }
        }
        let canonical = fs::canonicalize(&current).ok()?;
        if canonical == self.root || !canonical.starts_with(&self.root) {
            return None;
        }
        let metadata = fs::metadata(&canonical).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_ASSET_BYTES {
            return None;
        }
        fs::read(&canonical).ok()
    }
}

fn static_not_found() -> HttpResponse {
    HttpResponse::error(404, "not_found", "static asset not found")
}

/// Escapes a value for an HTML double-quoted attribute.
pub fn escape_html_attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Strict relative path validation for built UI assets: no percent escapes,
/// backslashes, NUL, control characters, empty/`.`/`..` segments, or hidden
/// files. Built Vite assets are ASCII alphanumeric plus `._-`.
pub fn is_safe_asset_relative_path(relative: &str) -> bool {
    if relative.is_empty()
        || relative.len() > 240
        || relative.starts_with('/')
        || relative.ends_with('/')
    {
        return false;
    }
    relative.split('/').all(is_safe_asset_segment)
}

fn is_safe_asset_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && !segment.starts_with('.')
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// MIME allowlist for built UI assets. Source maps and HTML under `/assets`
/// are deliberately not served.
pub fn mime_for_name(name: &str) -> Option<&'static str> {
    let (_, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        "ico" => Some("image/x-icon"),
        "woff2" => Some("font/woff2"),
        "woff" => Some("font/woff"),
        "ttf" => Some("font/ttf"),
        "json" => Some("application/json"),
        "txt" => Some("text/plain; charset=utf-8"),
        _ => None,
    }
}

/// True when a Vite-style content hash suffix is present (`name-<hash>.ext`),
/// permitting immutable caching for that asset.
pub fn is_fingerprinted(relative: &str) -> bool {
    let Some(file_name) = relative.rsplit('/').next() else {
        return false;
    };
    let Some((stem, _extension)) = file_name.rsplit_once('.') else {
        return false;
    };
    let Some((_, hash)) = stem.rsplit_once('-') else {
        return false;
    };
    hash.len() >= 8
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_attribute_values() {
        assert_eq!(
            escape_html_attribute(r#"a&<>"'"#),
            "a&amp;&lt;&gt;&quot;&#39;"
        );
    }

    #[test]
    fn asset_relative_paths_are_strict() {
        assert!(is_safe_asset_relative_path("index-abc12345.js"));
        assert!(is_safe_asset_relative_path("nested/logo-def67890.svg"));
        for bad in [
            "",
            "/absolute.js",
            "a//b.js",
            "a/",
            "../secret",
            "a/../b.js",
            "a/./b.js",
            ".hidden.js",
            "a%2f..%2fsecret",
            "a\\b.js",
            "a\0b.js",
            "a b.js",
        ] {
            assert!(
                !is_safe_asset_relative_path(bad),
                "{bad:?} should be rejected"
            );
        }
        assert!(is_safe_asset_relative_path("index-abc12345.js"));
        assert!(mime_for_name("index-abc12345.js").is_some());
        assert!(mime_for_name("index-abc12345.js.map").is_none());
        assert!(mime_for_name("page.html").is_none());
        assert!(is_fingerprinted("index-abc12345.js"));
        assert!(!is_fingerprinted("plain.js"));
        assert!(!is_fingerprinted("favicon.svg"));
    }
}
