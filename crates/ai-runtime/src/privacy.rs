use std::net::IpAddr;

use vmm_core::error::{AegisError, AegisErrorCode, Result};

/// Hard privacy guarantees: AegisDroid collects no telemetry, analytics, or user accounts.
pub const TELEMETRY_ENABLED: bool = false;
pub const ANALYTICS_ENABLED: bool = false;
pub const ACCOUNTS_REQUIRED: bool = false;

/// Strict outbound HTTPS allowlist for optional runtime/model downloads.
pub const DOWNLOAD_HOST_ALLOWLIST: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "huggingface.co",
];

/// Validated HTTP/HTTPS URL decomposed without external crates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
    pub is_ipv6: bool,
}

impl ParsedUrl {
    /// Returns the HTTP `Host` header value (omitting default port when standard).
    #[must_use]
    pub fn host_header(&self) -> String {
        let default_port = if self.scheme == "https" { 443 } else { 80 };
        let formatted_host = if self.is_ipv6 {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default_port {
            formatted_host
        } else {
            format!("{formatted_host}:{}", self.port)
        }
    }

    /// Returns the TCP `SocketAddr` host string suitable for `tokio::net::TcpStream::connect`.
    #[must_use]
    pub fn connect_addr(&self) -> String {
        if self.is_ipv6 {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// Returns the normalized origin (`scheme://host[:port]`).
    #[must_use]
    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.host_header())
    }
}

/// Parses an HTTP or HTTPS URL strictly, rejecting control characters and userinfo (`@`).
pub fn parse_http_url(raw: &str) -> Result<ParsedUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AegisError::invalid_input("URL must not be empty."));
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(AegisError::invalid_input(
            "URL contains whitespace or control characters.",
        ));
    }

    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("http://") {
        ("http".to_owned(), r)
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        ("https".to_owned(), r)
    } else if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
        ("http".to_owned(), &trimmed[7..])
    } else if trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        ("https".to_owned(), &trimmed[8..])
    } else {
        return Err(AegisError::invalid_input(
            "URL must start with http:// or https://.",
        ));
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => {
            let path = &rest[idx..];
            let without_fragment = path.split('#').next().unwrap_or(path);
            (&rest[..idx], without_fragment.to_owned())
        }
        None => {
            let auth = rest.split('#').next().unwrap_or(rest);
            let (auth_part, pq) = match auth.find('?') {
                Some(qidx) => (&auth[..qidx], format!("/{}", &auth[qidx..])),
                None => (auth, "/".to_owned()),
            };
            (auth_part, pq)
        }
    };

    if authority.is_empty() {
        return Err(AegisError::invalid_input("URL is missing a host."));
    }
    if authority.contains('@') {
        return Err(AegisError::invalid_input(
            "URLs with embedded userinfo credentials are rejected.",
        ));
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port, is_ipv6) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some(end) = bracketed.find(']') else {
            return Err(AegisError::invalid_input("Unclosed IPv6 bracket in URL."));
        };
        let ipv6_host = &bracketed[..end];
        let trailing = &bracketed[end + 1..];
        let port = if trailing.is_empty() {
            default_port
        } else if let Some(port_str) = trailing.strip_prefix(':') {
            parse_port(port_str)?
        } else {
            return Err(AegisError::invalid_input(
                "Unexpected characters after IPv6 address in URL.",
            ));
        };
        let addr: std::net::Ipv6Addr = ipv6_host
            .parse()
            .map_err(|_| AegisError::invalid_input("Invalid IPv6 host in URL."))?;
        (addr.to_string(), port, true)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_ascii_lowercase(), parse_port(p)?, false),
            None => (authority.to_ascii_lowercase(), default_port, false),
        }
    };

    if host.is_empty() {
        return Err(AegisError::invalid_input("URL host must not be empty."));
    }

    Ok(ParsedUrl {
        scheme,
        host,
        port,
        path_and_query,
        is_ipv6,
    })
}

fn parse_port(port_str: &str) -> Result<u16> {
    if port_str.is_empty() {
        return Err(AegisError::invalid_input("URL port must not be empty."));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| AegisError::invalid_input("Invalid TCP port in URL."))?;
    if port == 0 {
        return Err(AegisError::invalid_input("URL port 0 is not allowed."));
    }
    Ok(port)
}

/// Returns `true` strictly for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if trimmed == "localhost" {
        return true;
    }
    trimmed
        .parse::<IpAddr>()
        .is_ok_and(|addr| addr.is_loopback())
}

/// Enforces AegisDroid's default loopback-only policy for AI inference endpoints.
/// Non-local URLs are rejected unless `allow_remote` is explicitly `true`.
pub fn validate_inference_endpoint(url: &str, allow_remote: bool) -> Result<ParsedUrl> {
    let parsed = parse_http_url(url)?;
    if !is_loopback_host(&parsed.host) && !allow_remote {
        return Err(AegisError::new(
            AegisErrorCode::INVALID_INPUT,
            format!(
                "Blocked non-loopback AI endpoint '{}'. Remote endpoints are disabled by default \
                 to keep inference local and offline.",
                parsed.origin()
            ),
            true,
            Some(
                "Use a loopback server (127.0.0.1, localhost, or ::1), or explicitly enable \
                 allowRemote in AI settings."
                    .to_owned(),
            ),
        ));
    }
    Ok(parsed)
}

/// Enforces strict HTTPS + exact host allowlist for sidecar and model downloads.
pub fn validate_download_url(url: &str) -> Result<ParsedUrl> {
    let parsed = parse_http_url(url)?;
    if parsed.scheme != "https" {
        return Err(AegisError::new(
            AegisErrorCode::INVALID_INPUT,
            format!(
                "Download URL '{}' rejected: HTTPS is required for sidecar and model downloads.",
                parsed.origin()
            ),
            true,
            None,
        ));
    }
    let host = parsed.host.to_ascii_lowercase();
    if !DOWNLOAD_HOST_ALLOWLIST
        .iter()
        .any(|allowed| *allowed == host)
    {
        return Err(AegisError::new(
            AegisErrorCode::INVALID_INPUT,
            format!(
                "Download host '{}' is outside the outbound allowlist ({}).",
                parsed.host,
                DOWNLOAD_HOST_ALLOWLIST.join(", ")
            ),
            true,
            Some(
                "Use an approved GitHub or Hugging Face URL, or import a local verified file."
                    .to_owned(),
            ),
        ));
    }
    Ok(parsed)
}

/// Redacts probable secrets, API keys, bearer tokens, and passwords from prompt/UI text
/// before sending Android screen context to any AI endpoint.
#[must_use]
pub fn redact_secrets(input: &str) -> String {
    let mut out = redact_bearer_tokens(input);
    out = redact_known_prefixes(&out);
    out = redact_sensitive_kv_pairs(&out);
    out
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=')
}

fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let needle = "bearer ";
    while let Some(rel) = lower[cursor..].find(needle) {
        let start = cursor + rel;
        result.push_str(&input[cursor..start + needle.len()]);
        let val_start = start + needle.len();
        let val_end = input[val_start..]
            .find(|c: char| !is_token_char(c))
            .map_or(input.len(), |off| val_start + off);
        if val_end > val_start {
            result.push_str("[REDACTED]");
            cursor = val_end;
        } else {
            cursor = val_start;
        }
    }
    result.push_str(&input[cursor..]);
    result
}

fn redact_known_prefixes(input: &str) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 16),
        ("ghp_", 12),
        ("gho_", 12),
        ("ghu_", 12),
        ("ghs_", 12),
        ("hf_", 12),
        ("sk-", 16),
        ("AIza", 20),
    ];

    let mut out = input.to_owned();
    for (prefix, min_tail) in PREFIXES {
        let mut next = String::with_capacity(out.len());
        let mut cursor = 0usize;
        while let Some(rel) = out[cursor..].find(prefix) {
            let start = cursor + rel;
            let prev_is_word = out[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let tail_start = start + prefix.len();
            let tail_end = out[tail_start..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .map_or(out.len(), |off| tail_start + off);
            let tail_len = tail_end - tail_start;
            if !prev_is_word && tail_len >= *min_tail {
                next.push_str(&out[cursor..start]);
                next.push_str("[REDACTED]");
                cursor = tail_end;
            } else {
                next.push_str(&out[cursor..tail_start]);
                cursor = tail_start;
            }
        }
        next.push_str(&out[cursor..]);
        out = next;
    }
    out
}

fn redact_sensitive_kv_pairs(input: &str) -> String {
    const KEYS: &[&str] = &[
        "api_key",
        "apikey",
        "api-key",
        "password",
        "passwd",
        "secret",
        "access_token",
        "auth_token",
    ];

    let mut result = String::with_capacity(input.len());
    let mut i = 0usize;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        let lower_slice = input[i..].to_ascii_lowercase();
        let matched_key = KEYS.iter().find(|k| lower_slice.starts_with(**k));
        if let Some(key) = matched_key {
            let prev_is_word = input[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !prev_is_word {
                let mut pos = i + key.len();
                // Skip optional closing quote in JSON keys like "api_key": "..."
                let quote_before = i > 0 && (bytes[i - 1] == b'"' || bytes[i - 1] == b'\'');
                if quote_before && pos < bytes.len() && bytes[pos] == bytes[i - 1] {
                    pos += 1;
                }
                while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
                    pos += 1;
                }
                if pos < bytes.len() && (bytes[pos] == b'=' || bytes[pos] == b':') {
                    pos += 1;
                    while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
                        pos += 1;
                    }
                    if pos < bytes.len() && (bytes[pos] == b'"' || bytes[pos] == b'\'') {
                        let q = bytes[pos];
                        pos += 1;
                        result.push_str(&input[i..pos]);
                        let val_end = input[pos..]
                            .find(q as char)
                            .map_or(input.len(), |off| pos + off);
                        if val_end > pos {
                            result.push_str("[REDACTED]");
                            i = val_end;
                            continue;
                        }
                    } else {
                        result.push_str(&input[i..pos]);
                        let val_end = input[pos..]
                            .find(|c: char| {
                                c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '}')
                            })
                            .map_or(input.len(), |off| pos + off);
                        if val_end > pos {
                            result.push_str("[REDACTED]");
                            i = val_end;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        result.push(ch);
        i += ch.len_utf8();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_guard_blocks_remote_and_lookalikes() {
        assert!(validate_inference_endpoint("http://localhost:11434/v1", false).is_ok());
        assert!(validate_inference_endpoint("http://127.0.0.1:1234/v1", false).is_ok());
        assert!(validate_inference_endpoint("http://[::1]:1337/v1", false).is_ok());
        assert!(validate_inference_endpoint("https://api.openai.com/v1", false).is_err());
        assert!(validate_inference_endpoint("http://localhost.evil.com/v1", false).is_err());
        assert!(validate_inference_endpoint("http://127.0.0.1.evil.com/v1", false).is_err());
        assert!(validate_inference_endpoint("http://0.0.0.0:11434/v1", false).is_err());
        assert!(validate_inference_endpoint("http://user:pass@127.0.0.1:11434/v1", false).is_err());
        assert!(validate_inference_endpoint("https://api.example.com/v1", true).is_ok());
    }

    #[test]
    fn download_allowlist_enforces_https_and_exact_hosts() {
        assert!(validate_download_url(
            "https://github.com/ggml-org/llama.cpp/releases/download/b13642/llama-b13642-bin-win-vulkan-x64.zip"
        )
        .is_ok());
        assert!(validate_download_url("https://objects.githubusercontent.com/abc/def").is_ok());
        assert!(
            validate_download_url("https://huggingface.co/org/model/resolve/rev/a.gguf").is_ok()
        );
        assert!(validate_download_url("http://github.com/ggml-org/llama.cpp").is_err());
        assert!(validate_download_url("https://github.com.evil.com/file.zip").is_err());
        assert!(validate_download_url("https://example.com/model.gguf").is_err());
    }

    #[test]
    fn redacts_tokens_and_secret_fields() {
        let sample = r#"Bearer eyJhbGciOiJIUzI1NiJ9.abc {"api_key": "sk-1234567890abcdefghijklmnop", "title": "Settings"} password=mySecretValue hf_1234567890abcdef"#;
        let cleaned = redact_secrets(sample);
        assert!(!cleaned.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!cleaned.contains("sk-1234567890"));
        assert!(!cleaned.contains("mySecretValue"));
        assert!(!cleaned.contains("hf_1234567890abcdef"));
        assert!(cleaned.contains("Settings"));
        assert!(cleaned.contains("[REDACTED]"));
    }
}
