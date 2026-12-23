use serde_json::Value;
use vmm_core::error::{AegisError, AegisErrorCode, Result};

/// Maximum HTTP response header block size (`65,536` bytes).
pub const MAX_HEADER_BYTES: usize = 65_536;

/// Maximum HTTP chunk-size line length (`1,024` bytes).
pub const MAX_CHUNK_SIZE_LINE_BYTES: usize = 1_024;

/// Maximum buffered SSE event size (`1 MiB`).
pub const MAX_SSE_BUFFER_BYTES: usize = 1_048_576;

/// Parsed HTTP/1.1 response status line and headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponseMeta {
    pub status_code: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub is_chunked: bool,
    pub content_length: Option<u64>,
}

impl HttpResponseMeta {
    /// Looks up the first matching header case-insensitively.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Incremental event emitted by [`IncrementalHttpParser`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpParseEvent {
    Headers(HttpResponseMeta),
    Body(Vec<u8>),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpState {
    Headers,
    ChunkSize,
    ChunkData { remaining: usize },
    ChunkCrlf { expect_lf: bool },
    ChunkTrailer,
    ContentLength { remaining: u64 },
    Eof,
    Done,
}

/// Pure incremental HTTP/1.1 response state machine handling `1xx` skip,
/// `Content-Length`, `Transfer-Encoding: chunked`, and EOF framing across
/// arbitrary TCP chunk splits (down to 1 byte).
#[derive(Debug, Clone)]
pub struct IncrementalHttpParser {
    state: HttpState,
    buf: Vec<u8>,
    meta: Option<HttpResponseMeta>,
    head_request: bool,
}

impl Default for IncrementalHttpParser {
    fn default() -> Self {
        Self::new(false)
    }
}

impl IncrementalHttpParser {
    /// Creates a new incremental HTTP/1.1 response parser.
    #[must_use]
    pub fn new(head_request: bool) -> Self {
        Self {
            state: HttpState::Headers,
            buf: Vec::new(),
            meta: None,
            head_request,
        }
    }

    /// Returns the parsed response headers once available.
    #[must_use]
    pub fn meta(&self) -> Option<&HttpResponseMeta> {
        self.meta.as_ref()
    }

    /// Returns `true` when the response has completely finished.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.state == HttpState::Done
    }

    /// Feeds raw TCP bytes into the state machine and returns emitted events.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<HttpParseEvent>> {
        if self.state == HttpState::Done {
            return Ok(Vec::new());
        }
        self.buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        self.drain(&mut events)?;
        Ok(events)
    }

    /// Signals EOF from the underlying TCP stream.
    pub fn finish(&mut self) -> Result<Vec<HttpParseEvent>> {
        let mut events = Vec::new();
        self.drain(&mut events)?;
        match self.state {
            HttpState::Done => Ok(events),
            HttpState::Eof => {
                if !self.buf.is_empty() {
                    events.push(HttpParseEvent::Body(std::mem::take(&mut self.buf)));
                }
                self.state = HttpState::Done;
                events.push(HttpParseEvent::Done);
                Ok(events)
            }
            HttpState::Headers
            | HttpState::ChunkSize
            | HttpState::ChunkData { .. }
            | HttpState::ChunkCrlf { .. }
            | HttpState::ChunkTrailer
            | HttpState::ContentLength { .. } => Err(AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                "Unexpected EOF while parsing HTTP response.",
                true,
                None,
            )),
        }
    }

    fn drain(&mut self, events: &mut Vec<HttpParseEvent>) -> Result<()> {
        loop {
            match self.state {
                HttpState::Headers => {
                    let Some(end_idx) = find_header_end(&self.buf) else {
                        if self.buf.len() > MAX_HEADER_BYTES {
                            return Err(AegisError::new(
                                AegisErrorCode::INVALID_INPUT,
                                format!("HTTP response headers exceeded {MAX_HEADER_BYTES} bytes."),
                                true,
                                None,
                            ));
                        }
                        break;
                    };
                    let (header_end, delim_len) = end_idx;
                    if header_end > MAX_HEADER_BYTES {
                        return Err(AegisError::new(
                            AegisErrorCode::INVALID_INPUT,
                            format!("HTTP response headers exceeded {MAX_HEADER_BYTES} bytes."),
                            true,
                            None,
                        ));
                    }
                    let header_bytes: Vec<u8> = self.buf.drain(..header_end + delim_len).collect();
                    let raw = &header_bytes[..header_end];
                    let meta = parse_response_headers(raw)?;

                    // Skip 1xx interim responses (RFC 9112 §15.2) except 101 Switching Protocols.
                    if (100..200).contains(&meta.status_code) && meta.status_code != 101 {
                        continue;
                    }

                    let no_body = self.head_request
                        || meta.status_code == 204
                        || meta.status_code == 304
                        || meta.status_code == 101;
                    let next_state = if no_body {
                        HttpState::Done
                    } else if meta.is_chunked {
                        HttpState::ChunkSize
                    } else if let Some(len) = meta.content_length {
                        if len == 0 {
                            HttpState::Done
                        } else {
                            HttpState::ContentLength { remaining: len }
                        }
                    } else {
                        HttpState::Eof
                    };
                    self.meta = Some(meta.clone());
                    events.push(HttpParseEvent::Headers(meta));
                    self.state = next_state;
                    if next_state == HttpState::Done {
                        events.push(HttpParseEvent::Done);
                        break;
                    }
                }
                HttpState::ChunkSize => {
                    let Some(line_end) = find_crlf_or_lf(&self.buf) else {
                        if self.buf.len() > MAX_CHUNK_SIZE_LINE_BYTES {
                            return Err(AegisError::new(
                                AegisErrorCode::INVALID_INPUT,
                                format!(
                                    "HTTP chunk-size line exceeded {MAX_CHUNK_SIZE_LINE_BYTES} bytes."
                                ),
                                true,
                                None,
                            ));
                        }
                        break;
                    };
                    let (content_len, delim_len) = line_end;
                    if content_len > MAX_CHUNK_SIZE_LINE_BYTES {
                        return Err(AegisError::new(
                            AegisErrorCode::INVALID_INPUT,
                            format!(
                                "HTTP chunk-size line exceeded {MAX_CHUNK_SIZE_LINE_BYTES} bytes."
                            ),
                            true,
                            None,
                        ));
                    }
                    let line_bytes: Vec<u8> = self.buf.drain(..content_len + delim_len).collect();
                    let line_str =
                        std::str::from_utf8(&line_bytes[..content_len]).map_err(|_| {
                            AegisError::invalid_input("HTTP chunk-size line is not valid UTF-8.")
                        })?;
                    let hex_part = line_str.split(';').next().unwrap_or("").trim();
                    if hex_part.is_empty() || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(AegisError::invalid_input(format!(
                            "Malformed HTTP chunk size '{hex_part}'."
                        )));
                    }
                    let chunk_len = usize::from_str_radix(hex_part, 16)
                        .map_err(|_| AegisError::invalid_input("HTTP chunk size overflow."))?;
                    if chunk_len == 0 {
                        self.state = HttpState::ChunkTrailer;
                    } else {
                        self.state = HttpState::ChunkData {
                            remaining: chunk_len,
                        };
                    }
                }
                HttpState::ChunkData { remaining } => {
                    if self.buf.is_empty() {
                        break;
                    }
                    let take = remaining.min(self.buf.len());
                    let data: Vec<u8> = self.buf.drain(..take).collect();
                    events.push(HttpParseEvent::Body(data));
                    let left = remaining - take;
                    self.state = if left == 0 {
                        HttpState::ChunkCrlf { expect_lf: false }
                    } else {
                        HttpState::ChunkData { remaining: left }
                    };
                }
                HttpState::ChunkCrlf { expect_lf } => {
                    if self.buf.is_empty() {
                        break;
                    }
                    let b = self.buf.remove(0);
                    if expect_lf {
                        if b != b'\n' {
                            return Err(AegisError::invalid_input(
                                "Expected LF after CR terminating HTTP chunk data.",
                            ));
                        }
                        self.state = HttpState::ChunkSize;
                    } else if b == b'\r' {
                        self.state = HttpState::ChunkCrlf { expect_lf: true };
                    } else if b == b'\n' {
                        self.state = HttpState::ChunkSize;
                    } else {
                        return Err(AegisError::invalid_input(
                            "Expected CRLF terminating HTTP chunk data.",
                        ));
                    }
                }
                HttpState::ChunkTrailer => {
                    let Some((content_len, delim_len)) = find_crlf_or_lf(&self.buf) else {
                        if self.buf.len() > MAX_HEADER_BYTES {
                            return Err(AegisError::invalid_input(
                                "HTTP chunk trailer exceeded maximum header size.",
                            ));
                        }
                        break;
                    };
                    self.buf.drain(..content_len + delim_len);
                    if content_len == 0 {
                        self.state = HttpState::Done;
                        events.push(HttpParseEvent::Done);
                        break;
                    }
                }
                HttpState::ContentLength { remaining } => {
                    if self.buf.is_empty() {
                        break;
                    }
                    let max_take = usize::try_from(remaining).unwrap_or(usize::MAX);
                    let take = max_take.min(self.buf.len());
                    let data: Vec<u8> = self.buf.drain(..take).collect();
                    events.push(HttpParseEvent::Body(data));
                    let left = remaining - (take as u64);
                    if left == 0 {
                        self.state = HttpState::Done;
                        events.push(HttpParseEvent::Done);
                        break;
                    }
                    self.state = HttpState::ContentLength { remaining: left };
                }
                HttpState::Eof => {
                    if !self.buf.is_empty() {
                        events.push(HttpParseEvent::Body(std::mem::take(&mut self.buf)));
                    }
                    break;
                }
                HttpState::Done => break,
            }
        }
        Ok(())
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0usize;
    while i < buf.len() {
        if i + 3 < buf.len()
            && buf[i] == b'\r'
            && buf[i + 1] == b'\n'
            && buf[i + 2] == b'\r'
            && buf[i + 3] == b'\n'
        {
            return Some((i, 4));
        }
        if i + 1 < buf.len() && buf[i] == b'\n' && buf[i + 1] == b'\n' {
            return Some((i, 2));
        }
        i += 1;
    }
    None
}

fn find_crlf_or_lf(buf: &[u8]) -> Option<(usize, usize)> {
    for (i, &b) in buf.iter().enumerate() {
        if b == b'\r' {
            if i + 1 < buf.len() && buf[i + 1] == b'\n' {
                return Some((i, 2));
            }
            return None;
        }
        if b == b'\n' {
            return Some((i, 1));
        }
    }
    None
}

fn parse_response_headers(raw: &[u8]) -> Result<HttpResponseMeta> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| AegisError::invalid_input("HTTP response headers are not valid UTF-8."))?;
    let mut lines = text.split('\n').map(|l| l.trim_end_matches('\r'));
    let status_line = lines
        .next()
        .ok_or_else(|| AegisError::invalid_input("HTTP response is missing status line."))?;
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/1.") {
        return Err(AegisError::invalid_input(format!(
            "Unsupported HTTP version '{version}'."
        )));
    }
    let code_str = parts
        .next()
        .ok_or_else(|| AegisError::invalid_input("HTTP status line missing code."))?;
    let status_code: u16 = code_str.parse().map_err(|_| {
        AegisError::invalid_input(format!("Invalid HTTP status code '{code_str}'."))
    })?;
    let reason = parts.next().unwrap_or("").to_owned();

    let mut headers = Vec::new();
    let mut is_chunked = false;
    let mut content_length = None;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, val)) = line.split_once(':') else {
            return Err(AegisError::invalid_input(format!(
                "Malformed HTTP header line '{line}'."
            )));
        };
        let key = name.trim().to_owned();
        let value = val.trim().to_owned();
        if key.eq_ignore_ascii_case("transfer-encoding") {
            if value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("chunked"))
            {
                is_chunked = true;
            }
        } else if key.eq_ignore_ascii_case("content-length") {
            let parsed_len: u64 = value.parse().map_err(|_| {
                AegisError::invalid_input(format!("Invalid Content-Length header '{value}'."))
            })?;
            content_length = Some(parsed_len);
        }
        headers.push((key, value));
    }

    Ok(HttpResponseMeta {
        status_code,
        reason,
        headers,
        is_chunked,
        content_length: if is_chunked { None } else { content_length },
    })
}

/// Encodes an HTTP/1.1 request with `Connection: close`.
#[must_use]
pub fn encode_http_request(
    method: &str,
    path_and_query: &str,
    host_header: &str,
    content_type: Option<&str>,
    body: Option<&[u8]>,
    api_key: Option<&str>,
) -> Vec<u8> {
    let body_bytes = body.unwrap_or(&[]);
    let mut req = String::new();
    req.push_str(&format!(
        "{method} {path_and_query} HTTP/1.1\r\nHost: {host_header}\r\nAccept: application/json, text/event-stream\r\nConnection: close\r\n"
    ));
    if let Some(key) = api_key
        && !key.is_empty()
    {
        req.push_str(&format!("Authorization: Bearer {key}\r\n"));
    }
    if let Some(ct) = content_type {
        req.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    if !body_bytes.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");

    let mut out = req.into_bytes();
    out.extend_from_slice(body_bytes);
    out
}

/// Event emitted by [`SseDeltaParser`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseEvent {
    Delta {
        content: String,
        finish_reason: Option<String>,
    },
    Done,
}

/// Incremental UTF-8 + OpenAI Server-Sent Events (`choices[0].delta.content`) parser
/// resilient to arbitrary byte splits across multi-byte UTF-8 code points and CRLF boundaries.
#[derive(Debug, Clone, Default)]
pub struct SseDeltaParser {
    utf8_pending: Vec<u8>,
    line_buf: String,
    saw_cr: bool,
    event_data_lines: Vec<String>,
    finished: bool,
}

impl SseDeltaParser {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.finished
    }

    /// Feeds raw decoded HTTP body bytes and returns parsed SSE delta/done events.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>> {
        if self.finished {
            return Ok(Vec::new());
        }
        let text = self.decode_utf8_streaming(bytes)?;
        let mut events = Vec::new();

        for ch in text.chars() {
            if self.saw_cr {
                self.saw_cr = false;
                if ch == '\n' {
                    continue;
                }
            }
            if ch == '\r' {
                self.saw_cr = true;
                let line = std::mem::take(&mut self.line_buf);
                self.process_line(&line, &mut events)?;
            } else if ch == '\n' {
                let line = std::mem::take(&mut self.line_buf);
                self.process_line(&line, &mut events)?;
            } else {
                if self.line_buf.len() >= MAX_SSE_BUFFER_BYTES {
                    return Err(AegisError::invalid_input(
                        "SSE line exceeded maximum buffer size.",
                    ));
                }
                self.line_buf.push(ch);
            }
            if self.finished {
                break;
            }
        }
        Ok(events)
    }

    /// Flushes any remaining pending bytes/event lines at EOF.
    pub fn finish(&mut self) -> Result<Vec<SseEvent>> {
        if !self.utf8_pending.is_empty() {
            return Err(AegisError::invalid_input(
                "Incomplete multi-byte UTF-8 sequence at end of SSE stream.",
            ));
        }
        let mut events = Vec::new();
        if !self.finished && !self.line_buf.is_empty() {
            let line = std::mem::take(&mut self.line_buf);
            self.process_line(&line, &mut events)?;
        }
        if !self.finished && !self.event_data_lines.is_empty() {
            self.dispatch_event(&mut events)?;
        }
        Ok(events)
    }

    fn decode_utf8_streaming(&mut self, input: &[u8]) -> Result<String> {
        self.utf8_pending.extend_from_slice(input);
        let mut out = String::new();
        let mut offset = 0usize;
        while offset < self.utf8_pending.len() {
            match std::str::from_utf8(&self.utf8_pending[offset..]) {
                Ok(valid) => {
                    out.push_str(valid);
                    offset = self.utf8_pending.len();
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        let valid =
                            std::str::from_utf8(&self.utf8_pending[offset..offset + valid_up_to])
                                .map_err(|_| {
                                AegisError::invalid_input("UTF-8 decode internal mismatch.")
                            })?;
                        out.push_str(valid);
                        offset += valid_up_to;
                    }
                    if err.error_len().is_none() {
                        // Incomplete trailing UTF-8 character; keep for next feed().
                        break;
                    }
                    return Err(AegisError::invalid_input(
                        "Invalid UTF-8 byte sequence in SSE stream.",
                    ));
                }
            }
        }
        self.utf8_pending.drain(..offset);
        Ok(out)
    }

    fn process_line(&mut self, line: &str, events: &mut Vec<SseEvent>) -> Result<()> {
        if line.is_empty() {
            self.dispatch_event(events)?;
            return Ok(());
        }
        if line.starts_with(':') {
            return Ok(());
        }
        if let Some(rest) = line.strip_prefix("data:") {
            let payload = rest.strip_prefix(' ').unwrap_or(rest);
            self.event_data_lines.push(payload.to_owned());
        }
        Ok(())
    }

    fn dispatch_event(&mut self, events: &mut Vec<SseEvent>) -> Result<()> {
        if self.event_data_lines.is_empty() {
            return Ok(());
        }
        let payload = self.event_data_lines.join("\n");
        self.event_data_lines.clear();
        if payload.trim() == "[DONE]" {
            self.finished = true;
            events.push(SseEvent::Done);
            return Ok(());
        }
        let parsed: Value = serde_json::from_str(&payload).map_err(|err| {
            AegisError::invalid_input(format!("Invalid JSON in SSE data frame: {err}"))
        })?;
        let Some(choice) = parsed
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        else {
            return Ok(());
        };
        let finish_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let content = choice
            .get("delta")
            .and_then(|d| d.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if !content.is_empty() || finish_reason.is_some() {
            events.push(SseEvent::Delta {
                content,
                finish_reason,
            });
        }
        Ok(())
    }
}

/// Combined HTTP/1.1 + OpenAI SSE incremental stream parser.
#[derive(Debug, Clone, Default)]
pub struct HttpSseStreamParser {
    http: IncrementalHttpParser,
    sse: SseDeltaParser,
    http_status: Option<u16>,
    error_body: Vec<u8>,
}

impl HttpSseStreamParser {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn status_code(&self) -> Option<u16> {
        self.http_status
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.http.is_done() || self.sse.is_done()
    }

    /// Feeds raw TCP bytes and returns parsed SSE delta/done events.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<SseEvent>> {
        let http_events = self.http.feed(chunk)?;
        self.handle_http_events(http_events)
    }

    /// Signals EOF on the TCP stream and checks for non-2xx errors or incomplete framing.
    pub fn finish(&mut self) -> Result<Vec<SseEvent>> {
        let http_events = self.http.finish()?;
        let mut out = self.handle_http_events(http_events)?;
        if let Some(code) = self.http_status
            && !(200..300).contains(&code)
        {
            let body_msg = String::from_utf8_lossy(&self.error_body).trim().to_owned();
            return Err(AegisError::new(
                AegisErrorCode::AI_UNREACHABLE,
                format!("HTTP {code} from AI endpoint: {body_msg}"),
                true,
                None,
            ));
        }
        out.extend(self.sse.finish()?);
        Ok(out)
    }

    fn handle_http_events(&mut self, http_events: Vec<HttpParseEvent>) -> Result<Vec<SseEvent>> {
        let mut out = Vec::new();
        for ev in http_events {
            match ev {
                HttpParseEvent::Headers(meta) => {
                    self.http_status = Some(meta.status_code);
                }
                HttpParseEvent::Body(bytes) => {
                    if self.http_status.is_some_and(|c| !(200..300).contains(&c)) {
                        self.error_body.extend_from_slice(&bytes);
                    } else {
                        out.extend(self.sse.feed(&bytes)?);
                    }
                }
                HttpParseEvent::Done => {
                    if let Some(code) = self.http_status
                        && !(200..300).contains(&code)
                    {
                        let body_msg = String::from_utf8_lossy(&self.error_body).trim().to_owned();
                        return Err(AegisError::new(
                            AegisErrorCode::AI_UNREACHABLE,
                            format!("HTTP {code} from AI endpoint: {body_msg}"),
                            true,
                            None,
                        ));
                    }
                    out.extend(self.sse.finish()?);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chunked_sse_with_1xx_skip_and_split_utf8_byte_by_byte()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let sse_part1 = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi 🚀\"}}]}\r\n\r\n";
        let sse_part2 = "data: {\"choices\":[{\"delta\":{\"content\":\"日本語\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let raw = format!(
            "HTTP/1.1 100 Continue\r\n\r\n\
             HTTP/1.1 200 OK\r\n\
             Content-Type: text/event-stream\r\n\
             Transfer-Encoding: chunked\r\n\r\n\
             {:x};ext=1\r\n{}\r\n\
             {:x}\r\n{}\r\n\
             0\r\n\r\n",
            sse_part1.len(),
            sse_part1,
            sse_part2.len(),
            sse_part2
        );

        let mut parser = HttpSseStreamParser::new();
        let mut collected = String::new();
        let mut saw_done = false;
        let mut finish_reason = None;

        for b in raw.as_bytes() {
            for ev in parser.feed(std::slice::from_ref(b))? {
                match ev {
                    SseEvent::Delta {
                        content,
                        finish_reason: fr,
                    } => {
                        collected.push_str(&content);
                        if fr.is_some() {
                            finish_reason = fr;
                        }
                    }
                    SseEvent::Done => saw_done = true,
                }
            }
        }
        let tail = parser.finish()?;
        for ev in tail {
            if matches!(ev, SseEvent::Done) {
                saw_done = true;
            }
        }

        assert_eq!(parser.status_code(), Some(200));
        assert_eq!(collected, "Hi 🚀日本語");
        assert_eq!(finish_reason.as_deref(), Some("stop"));
        assert!(saw_done);
        Ok(())
    }

    #[test]
    fn enforces_header_and_chunk_size_caps() {
        let mut p1 = IncrementalHttpParser::new(false);
        let huge_headers = format!(
            "HTTP/1.1 200 OK\r\nX-Big: {}\r\n\r\n",
            "a".repeat(MAX_HEADER_BYTES + 10)
        );
        assert!(p1.feed(huge_headers.as_bytes()).is_err());

        let mut p2 = IncrementalHttpParser::new(false);
        let huge_chunk = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}\r\n",
            "1".repeat(MAX_CHUNK_SIZE_LINE_BYTES + 5)
        );
        assert!(p2.feed(huge_chunk.as_bytes()).is_err());
    }

    #[test]
    fn parses_content_length_and_eof_bodies() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let mut cl = IncrementalHttpParser::new(false);
        let evs = cl.feed(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello")?;
        assert!(matches!(evs.last(), Some(HttpParseEvent::Done)));

        let mut eof = IncrementalHttpParser::new(false);
        let mut body = Vec::new();
        for ev in eof.feed(b"HTTP/1.1 200 OK\r\n\r\nabc")? {
            if let HttpParseEvent::Body(b) = ev {
                body.extend_from_slice(&b);
            }
        }
        for ev in eof.finish()? {
            if let HttpParseEvent::Body(b) = ev {
                body.extend_from_slice(&b);
            }
        }
        assert_eq!(body, b"abc");

        let mut truncated = IncrementalHttpParser::new(false);
        truncated.feed(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhi")?;
        assert!(truncated.finish().is_err());
        Ok(())
    }
}
