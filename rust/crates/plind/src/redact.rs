//! Shared redaction for logs, diagnostics exports, and user-facing error text.
//!
//! Redaction is intentionally conservative: known secrets and configured paths
//! are replaced literally, then generic home-directory paths, emails, bearer
//! tokens, private key blocks, and sensitive key/value pairs (`token=`,
//! `Authorization:`, `serial=`, passwords, API keys, cookies) are masked.

use std::path::Path;

const REDACTED: &str = "[REDACTED]";

/// Redaction settings built from the machine's paths and session secrets.
#[derive(Debug, Clone, Default)]
pub struct RedactionContext {
    replacements: Vec<(String, String)>,
    secrets: Vec<String>,
}

impl RedactionContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a secret literal such as a per-session bearer token.
    pub fn add_secret(&mut self, secret: impl Into<String>) {
        let secret = secret.into();
        if secret.len() >= 3 {
            self.secrets.push(secret);
        }
    }

    /// Adds a path literal replaced by `placeholder`.
    pub fn add_path(&mut self, path: &Path, placeholder: &str) {
        let text = path.to_string_lossy();
        let trimmed = text.trim_end_matches('/');
        if trimmed.len() >= 2 && trimmed != "." && trimmed != "/" && !trimmed.is_empty() {
            self.replacements
                .push((trimmed.to_string(), placeholder.to_string()));
        }
    }

    /// Builds a context with HOME and configured config/data paths redacted.
    pub fn for_paths(
        home: Option<&Path>,
        config_path: Option<&Path>,
        data_dir: Option<&Path>,
        extra_secrets: &[String],
    ) -> Self {
        let mut context = Self::new();
        if let Some(home) = home {
            context.add_path(home, "$HOME");
            let xdg_config = home.join(".config");
            let xdg_data = home.join(".local/share");
            context.add_path(&xdg_config, "$XDG_CONFIG_HOME");
            context.add_path(&xdg_data, "$XDG_DATA_HOME");
        }
        if let Some(config_path) = config_path {
            context.add_path(config_path, "$CONFIG_PATH");
            if let Some(parent) = config_path.parent() {
                context.add_path(parent, "$CONFIG_DIR");
            }
        }
        if let Some(data_dir) = data_dir {
            context.add_path(data_dir, "$DATA_DIR");
        }
        for secret in extra_secrets {
            context.add_secret(secret.clone());
        }
        context.finish()
    }

    fn finish(mut self) -> Self {
        // Replace the longest literals first so nested paths become
        // placeholders rather than partial residual usernames.
        self.replacements.sort_by(|left, right| {
            right
                .0
                .len()
                .cmp(&left.0.len())
                .then_with(|| left.0.cmp(&right.0))
        });
        self.replacements.dedup_by(|left, right| left.0 == right.0);
        self.secrets
            .sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        self.secrets.dedup();
        self
    }

    pub fn redact(&self, input: &str) -> String {
        let mut text = redact_private_key_blocks(input);
        for secret in &self.secrets {
            if !secret.is_empty() {
                text = text.replace(secret, REDACTED);
            }
        }
        for (source, replacement) in &self.replacements {
            text = replace_path_occurrences(&text, source, replacement);
        }
        text = redact_generic_home_paths(&text);
        text = redact_sensitive_line_values(&text);
        text = redact_bearer_tokens(&text);
        text = redact_emails(&text);
        text
    }
}

fn redact_private_key_blocks(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut in_private_block = false;
    for segment in input.split_inclusive('\n') {
        let (line, newline) = match segment.strip_suffix('\n') {
            Some(line) => (line, "\n"),
            None => (segment, ""),
        };
        if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----") {
            in_private_block = true;
            output.push_str("[REDACTED_PRIVATE_KEY]");
            output.push_str(newline);
            continue;
        }
        if in_private_block {
            if line.contains("-----END ") && line.contains("PRIVATE KEY-----") {
                in_private_block = false;
            }
            continue;
        }
        output.push_str(line);
        output.push_str(newline);
    }
    if in_private_block && !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

fn replace_path_occurrences(text: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(relative) = text[cursor..].find(needle) {
        let start = cursor + relative;
        let end = start + needle.len();
        let boundary_ok = text[end..]
            .chars()
            .next()
            .is_none_or(|next| !next.is_ascii_alphanumeric() && next != '_' && next != '-');
        if boundary_ok {
            output.push_str(&text[cursor..start]);
            output.push_str(replacement);
            cursor = end;
        } else {
            output.push_str(&text[cursor..start + needle.len()]);
            cursor = end;
        }
    }
    output.push_str(&text[cursor..]);
    output
}

fn is_path_delimiter(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '"' | '\'' | '<' | '>' | ',' | ';' | ':' | ')' | ']' | '}' | '(' | '[' | '{'
        )
}

fn redact_generic_home_paths(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let rest = &text[index..];
        let prefix = if rest.starts_with("/home/") {
            Some("/home/")
        } else if rest.starts_with("/Users/") {
            Some("/Users/")
        } else {
            None
        };
        if let Some(prefix) = prefix {
            let user_start = index + prefix.len();
            let mut user_end = user_start;
            while let Some(character) = text[user_end..].chars().next() {
                if character == '/' || is_path_delimiter(character) {
                    break;
                }
                user_end += character.len_utf8();
            }
            if user_end > user_start {
                output.push_str("$HOME");
                index = user_end;
                continue;
            }
        }
        let character = rest.chars().next().expect("index is at char boundary");
        output.push(character);
        index += character.len_utf8();
    }
    output
}

/// Returns true when a key/value key name looks sensitive.
pub fn is_sensitive_key(key: &str) -> bool {
    sensitive_key(key)
}

/// Recursively redacts JSON string values and sensitive keys while preserving
/// valid JSON structure.
pub fn redact_json_value(value: &mut serde_json::Value, context: &RedactionContext) {
    use serde_json::Value;
    match value {
        Value::String(text) => {
            *text = context.redact(text);
        }
        Value::Array(items) => {
            for item in items {
                redact_json_value(item, context);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                // Structural objects (for example the diagnostics `session`
                // summary) are recursed so their safe scalar fields remain
                // visible while sensitive leaf values are masked.
                if sensitive_key(key) && !item.is_object() {
                    *item = Value::String(REDACTED.to_string());
                } else {
                    redact_json_value(item, context);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn normalized_key(key: &str) -> String {
    key.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn sensitive_key(key: &str) -> bool {
    let normalized = normalized_key(key);
    if normalized.is_empty() {
        return false;
    }
    const SUFFIXES: &[&str] = &[
        "token",
        "tokens",
        "secret",
        "secrets",
        "password",
        "passwords",
        "passwd",
        "pwd",
        "passphrase",
        "passcode",
        "key",
        "secretkey",
        "privatekey",
        "signingkey",
        "authorization",
        "authentication",
        "auth",
        "cookie",
        "cookies",
        "setcookie",
        "sig",
        "signature",
        "session",
        "sessions",
        "sessionid",
        "credential",
        "credentials",
        "serial",
        "serialnumber",
        "serialno",
        "email",
        "bearer",
    ];
    SUFFIXES.iter().any(|suffix| normalized.ends_with(suffix))
}

/// Header-style values (auth/credential/cookie/token/key-like names) consume
/// the rest of the line when the delimiter is a colon so multi-word credentials
/// such as `X-Auth: value with spaces` do not leak trailing words.
fn header_sensitive_key(key: &str) -> bool {
    let normalized = normalized_key(key);
    const HEADER_SUFFIXES: &[&str] = &[
        "auth",
        "authorization",
        "authentication",
        "cookie",
        "cookies",
        "setcookie",
        "credential",
        "credentials",
        "password",
        "passwords",
        "passwd",
        "pwd",
        "passphrase",
        "passcode",
        "token",
        "secret",
        "key",
        "session",
        "sessionid",
        "signature",
        "sig",
        "bearer",
        "serial",
        "serialnumber",
        "serialno",
        "email",
    ];
    HEADER_SUFFIXES
        .iter()
        .any(|suffix| normalized.ends_with(suffix))
}

fn find_quoted_end(bytes: &[u8], quote: u8, start_after_quote: usize) -> Option<usize> {
    let mut index = start_after_quote;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn redact_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut output = String::with_capacity(line.len());
    let mut cursor = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte != b'=' && byte != b':' {
            index += 1;
            continue;
        }
        if byte == b':' && bytes.get(index + 1) == Some(&b':') {
            index += 2;
            continue;
        }
        // Collect an identifier-like key immediately before the delimiter,
        // allowing whitespace and a closing quote between the key and `:`.
        let mut key_end = index;
        while key_end > cursor && bytes[key_end - 1] == b' ' {
            key_end -= 1;
        }
        let mut quoted_key = false;
        if key_end > cursor && (bytes[key_end - 1] == b'"' || bytes[key_end - 1] == b'\'') {
            quoted_key = true;
            key_end -= 1;
        }
        let mut key_start = key_end;
        while key_start > cursor {
            let candidate = bytes[key_start - 1];
            if candidate.is_ascii_alphanumeric() || matches!(candidate, b'_' | b'-' | b'.') {
                key_start -= 1;
            } else {
                break;
            }
        }
        let key = &line[key_start..key_end];
        if key.is_empty() || !sensitive_key(key) {
            index += 1;
            continue;
        }
        let _ = quoted_key;
        let mut value_start = index + 1;
        while value_start < bytes.len() && bytes[value_start] == b' ' {
            value_start += 1;
        }
        if value_start >= bytes.len() {
            index += 1;
            continue;
        }
        if value_start == cursor {
            index += 1;
            continue;
        }
        output.push_str(&line[cursor..value_start]);
        let header_like = byte == b':' && header_sensitive_key(key);
        let first = bytes[value_start];
        if first == b'"' || first == b'\'' {
            if let Some(close) = find_quoted_end(bytes, first, value_start + 1) {
                output.push(first as char);
                output.push_str(REDACTED);
                output.push(first as char);
                cursor = close + 1;
                index = cursor;
                continue;
            }
        }
        let mut value_end = value_start;
        if header_like {
            value_end = bytes.len();
        } else {
            while value_end < bytes.len() {
                let current = bytes[value_end];
                if current.is_ascii_whitespace()
                    || matches!(
                        current,
                        b',' | b';' | b'&' | b'"' | b'\'' | b'<' | b'>' | b']' | b'}' | b')'
                    )
                {
                    break;
                }
                value_end += 1;
            }
        }
        if value_end > value_start {
            output.push_str(REDACTED);
            cursor = value_end;
            index = value_end;
        } else {
            index += 1;
        }
    }
    output.push_str(&line[cursor..]);
    output
}

fn redact_sensitive_line_values(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for segment in input.split_inclusive('\n') {
        let (line, newline) = match segment.strip_suffix('\n') {
            Some(line) => (line, "\n"),
            None => (segment, ""),
        };
        output.push_str(&redact_line(line));
        output.push_str(newline);
    }
    output
}

fn redact_bearer_tokens(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(relative) = input[cursor..].to_ascii_lowercase().find("bearer ") {
        let start = cursor + relative;
        let token_start = start + "bearer ".len();
        let mut token_end = token_start;
        while let Some(character) = input[token_end..].chars().next() {
            if character.is_whitespace()
                || matches!(
                    character,
                    '"' | '\'' | ',' | '}' | ']' | ')' | ';' | '&' | '<' | '>'
                )
            {
                break;
            }
            token_end += character.len_utf8();
        }
        output.push_str(&input[cursor..token_start]);
        if token_end > token_start {
            output.push_str(REDACTED);
        }
        cursor = token_end;
    }
    output.push_str(&input[cursor..]);
    output
}

fn is_email_local(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '%' | '+' | '-')
}

fn is_email_domain(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '.' | '-')
}

fn redact_emails(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        let character = input[index..].chars().next().expect("char boundary");
        if is_email_local(character) {
            let mut local_end = index;
            while let Some(next) = input[local_end..].chars().next() {
                if is_email_local(next) {
                    local_end += next.len_utf8();
                } else {
                    break;
                }
            }
            if input.as_bytes().get(local_end) == Some(&b'@') {
                let mut domain_end = local_end + 1;
                let mut saw_dot = false;
                while let Some(next) = input[domain_end..].chars().next() {
                    if is_email_domain(next) {
                        if next == '.' {
                            saw_dot = true;
                        }
                        domain_end += next.len_utf8();
                    } else {
                        break;
                    }
                }
                let domain = &input[local_end + 1..domain_end];
                if saw_dot
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && domain.len() >= 3
                {
                    output.push_str("[REDACTED_EMAIL]");
                    index = domain_end;
                    continue;
                }
            }
        }
        output.push(character);
        index += character.len_utf8();
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> RedactionContext {
        RedactionContext::for_paths(
            Some(Path::new("/home/alice")),
            Some(Path::new("/home/alice/.config/plin/config.toml")),
            Some(Path::new("/home/alice/.local/share/plin")),
            &["SUPERSECRETTOKEN123".to_string()],
        )
    }

    #[test]
    fn redacts_paths_homes_emails_and_serials() {
        let text =
            "config=/home/alice/.config/plin/config.toml data=/home/alice/.local/share/plin\n\
                    other=/home/bob/secret.txt serial=SN-12345 mail=alice@example.org\n\
                    users=/Users/carol/tmp";
        let redacted = context().redact(text);
        assert!(!redacted.contains("alice"), "{redacted}");
        assert!(!redacted.contains("bob"), "{redacted}");
        assert!(!redacted.contains("carol"), "{redacted}");
        assert!(!redacted.contains("SN-12345"), "{redacted}");
        assert!(!redacted.contains("alice@example.org"), "{redacted}");
        assert!(redacted.contains("$CONFIG_PATH"), "{redacted}");
        assert!(redacted.contains("$DATA_DIR"), "{redacted}");
        assert!(redacted.contains("$HOME"), "{redacted}");
        assert!(redacted.contains("[REDACTED_EMAIL]"), "{redacted}");
    }

    #[test]
    fn redacts_tokens_headers_queries_and_env_secrets() {
        let text = "Authorization: Bearer abc.def.ghi\n\
                    token=QUERYSECRET&x=1\n\
                    {\"token\": \"JSONSECRET\", \"api_key\": \"ENVSECRET\"}\n\
                    export MY_SECRET=VALUE123\n\
                    literal SUPERSECRETTOKEN123\n\
                    serial: SER-9";
        let redacted = context().redact(text);
        for secret in [
            "abc.def.ghi",
            "QUERYSECRET",
            "JSONSECRET",
            "ENVSECRET",
            "VALUE123",
            "SUPERSECRETTOKEN123",
            "SER-9",
        ] {
            assert!(!redacted.contains(secret), "{secret} leaked in {redacted}");
        }
        assert!(redacted.contains("[REDACTED]"), "{redacted}");
    }

    #[test]
    fn redacts_private_key_blocks() {
        let text = "before\n-----BEGIN PRIVATE KEY-----\nABCDEF\n-----END PRIVATE KEY-----\nafter";
        let redacted = RedactionContext::new().redact(text);
        assert!(!redacted.contains("ABCDEF"));
        assert!(redacted.contains("[REDACTED_PRIVATE_KEY]"));
        assert!(redacted.contains("before"));
        assert!(redacted.contains("after"));
    }

    #[test]
    fn redacts_expanded_query_and_header_secret_keys() {
        let text = "GET /cb?sig=SIGPLANT1&auth=AUTHPLANT2&key=KEYPLANT3&access_key=ACCESS4\n\
                    &api-key=APIKEY5&x-api-key=XAPI6&session=SESSION7&session_id=SID8\n\
                    &token=TOKEN9&access_token=ATOKEN10&secret=SECRET11&password=PASS12\n\
                    &passwd=PASSWD13&pwd=PWD14&signature=SIG15&credential=CRED16\n\
                    X-Auth: XAUTH HEADER VALUE 17\n\
                    X-Api-Key: API KEY HEADER VALUE 18\n\
                    Proxy-Authorization: Basic PROXYCREDENTIAL19\n\
                    Set-Cookie: session=COOKIE20; HttpOnly; Path=/\n\
                    Cookie: a=b; c=COOKIE21\n\
                    {\"sig\":\"JSONSIG22\",\"auth\":\"JSONAUTH23\",\"key\":\"JSONKEY24\",\"session\":\"JSONSESSION25\",\"pwd\":\"JSONPWD26\"}";
        let redacted = context().redact(text);
        for secret in [
            "SIGPLANT1",
            "AUTHPLANT2",
            "KEYPLANT3",
            "ACCESS4",
            "APIKEY5",
            "XAPI6",
            "SESSION7",
            "SID8",
            "TOKEN9",
            "ATOKEN10",
            "SECRET11",
            "PASS12",
            "PASSWD13",
            "PWD14",
            "SIG15",
            "CRED16",
            "HEADER VALUE 17",
            "API KEY HEADER VALUE 18",
            "PROXYCREDENTIAL19",
            "COOKIE20",
            "COOKIE21",
            "JSONSIG22",
            "JSONAUTH23",
            "JSONKEY24",
            "JSONSESSION25",
            "JSONPWD26",
        ] {
            assert!(!redacted.contains(secret), "leaked {secret} in {redacted}");
        }
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn keeps_edid_hashes_and_ordinary_values() {
        let text = "id=edid:sha256:0123456789abcdef mode=1920x1080";
        let redacted = context().redact(text);
        assert_eq!(redacted, text);
    }
}
