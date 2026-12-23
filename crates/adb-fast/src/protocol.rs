use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use vmm_core::error::{AegisError, AegisErrorCode, Result};

use crate::screencap::{DEFAULT_MAX_CAPTURE_BYTES, ScreenCapture};
use crate::sideloader::PackageBundlePlan;

/// ADB transport protocol command IDs (little-endian 4-byte ASCII tags).
pub mod adb_cmd {
    pub const A_SYNC: u32 = u32::from_le_bytes(*b"SYNC");
    pub const A_CNXN: u32 = u32::from_le_bytes(*b"CNXN");
    pub const A_OPEN: u32 = u32::from_le_bytes(*b"OPEN");
    pub const A_OKAY: u32 = u32::from_le_bytes(*b"OKAY");
    pub const A_CLSE: u32 = u32::from_le_bytes(*b"CLSE");
    pub const A_WRTE: u32 = u32::from_le_bytes(*b"WRTE");
    pub const A_AUTH: u32 = u32::from_le_bytes(*b"AUTH");

    pub const A_VERSION: u32 = 0x0100_0001;
    pub const A_MAXDATA: u32 = 256 * 1024;
    pub const HARD_MAX_PAYLOAD: usize = 16 * 1024 * 1024;

    pub const AUTH_TOKEN: u32 = 1;
    pub const AUTH_SIGNATURE: u32 = 2;
    pub const AUTH_RSAPUBLICKEY: u32 = 3;

    pub const SYNC_STAT: [u8; 4] = *b"STAT";
    pub const SYNC_SEND: [u8; 4] = *b"SEND";
    pub const SYNC_RECV: [u8; 4] = *b"RECV";
    pub const SYNC_DATA: [u8; 4] = *b"DATA";
    pub const SYNC_DONE: [u8; 4] = *b"DONE";
    pub const SYNC_OKAY: [u8; 4] = *b"OKAY";
    pub const SYNC_FAIL: [u8; 4] = *b"FAIL";
    pub const SYNC_QUIT: [u8; 4] = *b"QUIT";
    pub const SYNC_DATA_MAX: usize = 64 * 1024;
}

/// 24-byte ADB wire message header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdbMessageHeader {
    pub command: u32,
    pub arg0: u32,
    pub arg1: u32,
    pub data_length: u32,
    pub data_check: u32,
    pub magic: u32,
}

impl AdbMessageHeader {
    /// Builds a valid header computing byte-sum checksum and inverted magic word.
    #[must_use]
    pub fn new(command: u32, arg0: u32, arg1: u32, payload: &[u8]) -> Self {
        let data_length = payload.len() as u32;
        let data_check = compute_adb_checksum(payload);
        Self {
            command,
            arg0,
            arg1,
            data_length,
            data_check,
            magic: command ^ 0xffff_ffff,
        }
    }

    /// Encodes the 24-byte header in little-endian wire order.
    #[must_use]
    pub fn encode(&self) -> [u8; 24] {
        let mut out = [0u8; 24];
        out[0..4].copy_from_slice(&self.command.to_le_bytes());
        out[4..8].copy_from_slice(&self.arg0.to_le_bytes());
        out[8..12].copy_from_slice(&self.arg1.to_le_bytes());
        out[12..16].copy_from_slice(&self.data_length.to_le_bytes());
        out[16..20].copy_from_slice(&self.data_check.to_le_bytes());
        out[20..24].copy_from_slice(&self.magic.to_le_bytes());
        out
    }

    /// Decodes and validates a 24-byte little-endian ADB header.
    pub fn decode(raw: &[u8; 24], max_payload: usize) -> Result<Self> {
        let command = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let arg0 = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        let arg1 = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let data_length = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
        let data_check = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);
        let magic = u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);

        if magic != (command ^ 0xffff_ffff) {
            return Err(AegisError::invalid_input(format!(
                "ADB header magic mismatch: command=0x{command:08x}, magic=0x{magic:08x}."
            )));
        }
        if !is_known_command(command) {
            return Err(AegisError::invalid_input(format!(
                "Unknown ADB command word: 0x{command:08x}."
            )));
        }
        if data_length as usize > max_payload {
            return Err(AegisError::invalid_input(format!(
                "ADB payload length {data_length} exceeds limit {max_payload}."
            )));
        }

        Ok(Self {
            command,
            arg0,
            arg1,
            data_length,
            data_check,
            magic,
        })
    }

    /// Verifies that `payload` matches both `data_length` and `data_check`.
    pub fn verify_payload(&self, payload: &[u8]) -> Result<()> {
        if payload.len() != self.data_length as usize {
            return Err(AegisError::invalid_input(format!(
                "ADB payload length mismatch: header={}, actual={}.",
                self.data_length,
                payload.len()
            )));
        }
        let actual_check = compute_adb_checksum(payload);
        if actual_check != self.data_check {
            return Err(AegisError::invalid_input(format!(
                "ADB payload checksum mismatch: header=0x{0:08x}, actual=0x{actual_check:08x}.",
                self.data_check
            )));
        }
        Ok(())
    }

    /// Returns the 4-character ASCII tag if valid UTF-8.
    #[must_use]
    pub fn command_tag(&self) -> String {
        String::from_utf8_lossy(&self.command.to_le_bytes()).into_owned()
    }
}

/// Complete ADB wire message (header + payload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbPacket {
    pub header: AdbMessageHeader,
    pub payload: Vec<u8>,
}

impl AdbPacket {
    #[must_use]
    pub fn new(command: u32, arg0: u32, arg1: u32, payload: Vec<u8>) -> Self {
        let header = AdbMessageHeader::new(command, arg0, arg1, &payload);
        Self { header, payload }
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(24 + self.payload.len());
        buf.extend_from_slice(&self.header.encode());
        buf.extend_from_slice(&self.payload);
        buf
    }
}

/// Computes the ADB wire checksum (wrapping sum of all payload bytes).
#[must_use]
pub fn compute_adb_checksum(payload: &[u8]) -> u32 {
    payload
        .iter()
        .fold(0u32, |acc, &b| acc.wrapping_add(u32::from(b)))
}

fn is_known_command(cmd: u32) -> bool {
    matches!(
        cmd,
        adb_cmd::A_SYNC
            | adb_cmd::A_CNXN
            | adb_cmd::A_OPEN
            | adb_cmd::A_OKAY
            | adb_cmd::A_CLSE
            | adb_cmd::A_WRTE
            | adb_cmd::A_AUTH
    )
}

/// Encodes an ADB `SYNC` sub-frame (`id: [u8; 4]` + `len/arg: u32 LE` + optional bytes).
#[must_use]
pub fn encode_sync_frame(id: [u8; 4], arg_or_len: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(&id);
    out.extend_from_slice(&arg_or_len.to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// Encodes `SEND` payload (`"<remote_path>,<mode>"`) into a `SYNC` frame.
pub fn encode_sync_send(remote_path: &str, mode: u32) -> Result<Vec<u8>> {
    if remote_path.is_empty() || remote_path.contains('\0') {
        return Err(AegisError::invalid_input("Invalid remote ADB push path."));
    }
    let spec = format!("{remote_path},{mode}");
    let len = u32::try_from(spec.len())
        .map_err(|_| AegisError::invalid_input("Remote ADB path length overflow."))?;
    Ok(encode_sync_frame(adb_cmd::SYNC_SEND, len, spec.as_bytes()))
}

/// Encodes `STAT` or `RECV` path request into a `SYNC` frame.
pub fn encode_sync_path_cmd(id: [u8; 4], remote_path: &str) -> Result<Vec<u8>> {
    if id != adb_cmd::SYNC_STAT && id != adb_cmd::SYNC_RECV {
        return Err(AegisError::invalid_input(
            "Expected SYNC STAT or RECV command tag.",
        ));
    }
    if remote_path.is_empty() || remote_path.contains('\0') {
        return Err(AegisError::invalid_input("Invalid remote ADB path."));
    }
    let len = u32::try_from(remote_path.len())
        .map_err(|_| AegisError::invalid_input("Remote ADB path length overflow."))?;
    Ok(encode_sync_frame(id, len, remote_path.as_bytes()))
}

/// Encodes a `DATA` chunk (`<= 64 KiB`) into a `SYNC` frame.
pub fn encode_sync_data(chunk: &[u8]) -> Result<Vec<u8>> {
    if chunk.len() > adb_cmd::SYNC_DATA_MAX {
        return Err(AegisError::invalid_input(format!(
            "SYNC DATA chunk ({} bytes) exceeds 64 KiB cap.",
            chunk.len()
        )));
    }
    Ok(encode_sync_frame(
        adb_cmd::SYNC_DATA,
        chunk.len() as u32,
        chunk,
    ))
}

/// Encodes `DONE` with file modification timestamp.
#[must_use]
pub fn encode_sync_done(mtime: u32) -> Vec<u8> {
    encode_sync_frame(adb_cmd::SYNC_DONE, mtime, &[])
}

/// Encodes `QUIT` to end a `SYNC` session.
#[must_use]
pub fn encode_sync_quit() -> Vec<u8> {
    encode_sync_frame(adb_cmd::SYNC_QUIT, 0, &[])
}

/// Reads a single verified [`AdbPacket`] from an async stream.
pub async fn read_adb_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
    max_payload: usize,
) -> Result<AdbPacket> {
    let mut header_buf = [0u8; 24];
    reader.read_exact(&mut header_buf).await?;
    let header = AdbMessageHeader::decode(&header_buf, max_payload)?;
    let mut payload = vec![0u8; header.data_length as usize];
    if !payload.is_empty() {
        reader.read_exact(&mut payload).await?;
    }
    header.verify_payload(&payload)?;
    Ok(AdbPacket { header, payload })
}

/// Writes a complete [`AdbPacket`] to an async stream and flushes it.
pub async fn write_adb_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    packet: &AdbPacket,
) -> Result<()> {
    let encoded = packet.encode();
    writer.write_all(&encoded).await?;
    writer.flush().await?;
    Ok(())
}

/// Timeout and size guard configuration for [`TcpAdbClient`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdbClientConfig {
    pub connect_timeout_ms: u64,
    pub io_timeout_ms: u64,
    pub max_response_bytes: usize,
    pub max_data: u32,
}

impl Default for AdbClientConfig {
    fn default() -> Self {
        Self {
            connect_timeout_ms: 5_000,
            io_timeout_ms: 15_000,
            max_response_bytes: DEFAULT_MAX_CAPTURE_BYTES,
            max_data: adb_cmd::A_MAXDATA,
        }
    }
}

/// Discovered Android ADB device entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub serial: String,
    pub state: String,
    pub banner: Option<String>,
}

/// Parses `adb devices` stdout output lines into structured [`DeviceInfo`] entries.
#[must_use]
pub fn parse_adb_devices_output(output: &str) -> Vec<DeviceInfo> {
    output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let mut parts = trimmed.split_whitespace();
            let serial = parts.next()?;
            let state = parts.next()?;
            Some(DeviceInfo {
                serial: serial.to_owned(),
                state: state.to_owned(),
                banner: None,
            })
        })
        .collect()
}

/// Async ADB client trait enabling loopback TCP transport and deterministic test mocks.
#[async_trait]
pub trait AdbClient: Send + Sync {
    async fn connect(&mut self) -> Result<String>;
    async fn list_devices(&mut self) -> Result<Vec<DeviceInfo>>;
    async fn shell_exec(&mut self, command: &str) -> Result<String>;
    async fn push_file(
        &mut self,
        remote_path: &str,
        data: &[u8],
        mode: u32,
        mtime: u32,
    ) -> Result<()>;
    async fn screencap_png(&mut self) -> Result<ScreenCapture>;
    async fn disconnect(&mut self) -> Result<()>;
}

/// Pure-Rust async ADB TCP transport speaking real `CNXN`/`OPEN`/`OKAY`/`WRTE`/`CLSE`/`SYNC`.
pub struct TcpAdbClient {
    addr: String,
    config: AdbClientConfig,
    stream: Option<TcpStream>,
    peer_banner: Option<String>,
    peer_max_data: u32,
    next_local_id: u32,
}

impl TcpAdbClient {
    #[must_use]
    pub fn new(addr: impl Into<String>, config: AdbClientConfig) -> Self {
        Self {
            addr: addr.into(),
            config,
            stream: None,
            peer_banner: None,
            peer_max_data: adb_cmd::A_MAXDATA,
            next_local_id: 1,
        }
    }

    fn io_timeout(&self) -> Duration {
        Duration::from_millis(self.config.io_timeout_ms)
    }

    fn next_id(&mut self) -> u32 {
        let id = self.next_local_id;
        self.next_local_id = if id >= u32::MAX - 1 { 1 } else { id + 1 };
        id
    }

    fn active_stream(&mut self) -> Result<&mut TcpStream> {
        self.stream.as_mut().ok_or_else(|| {
            AegisError::new(
                AegisErrorCode::ADB_TIMEOUT,
                "ADB TCP client is not connected.",
                true,
                Some("Call connect() before issuing ADB commands.".to_owned()),
            )
        })
    }

    async fn read_pkt(&mut self) -> Result<AdbPacket> {
        let timeout = self.io_timeout();
        let max_payload = self
            .config
            .max_response_bytes
            .min(adb_cmd::HARD_MAX_PAYLOAD)
            .max(self.peer_max_data as usize);
        let stream = self.active_stream()?;
        tokio::time::timeout(timeout, read_adb_packet(stream, max_payload))
            .await
            .map_err(|_| adb_timeout_err("Timed out waiting for ADB packet."))?
    }

    async fn write_pkt(&mut self, packet: &AdbPacket) -> Result<()> {
        let timeout = self.io_timeout();
        let stream = self.active_stream()?;
        tokio::time::timeout(timeout, write_adb_packet(stream, packet))
            .await
            .map_err(|_| adb_timeout_err("Timed out writing ADB packet."))?
    }

    async fn open_stream(&mut self, destination: &str) -> Result<(u32, u32)> {
        let local_id = self.next_id();
        let mut payload = destination.as_bytes().to_vec();
        payload.push(0);
        let open = AdbPacket::new(adb_cmd::A_OPEN, local_id, 0, payload);
        self.write_pkt(&open).await?;

        let resp = self.read_pkt().await?;
        match resp.header.command {
            adb_cmd::A_OKAY if resp.header.arg1 == local_id => Ok((local_id, resp.header.arg0)),
            adb_cmd::A_CLSE => Err(AegisError::process_failed(format!(
                "ADB rejected OPEN for '{destination}'."
            ))),
            other => Err(AegisError::invalid_input(format!(
                "Unexpected ADB response 0x{other:08x} while opening '{destination}'."
            ))),
        }
    }

    async fn read_stream_to_close(
        &mut self,
        local_id: u32,
        remote_id: u32,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let pkt = self.read_pkt().await?;
            match pkt.header.command {
                adb_cmd::A_WRTE if pkt.header.arg1 == local_id => {
                    if out.len().saturating_add(pkt.payload.len()) > max_bytes {
                        let clse = AdbPacket::new(adb_cmd::A_CLSE, local_id, remote_id, Vec::new());
                        let _ = self.write_pkt(&clse).await;
                        return Err(AegisError::invalid_input(format!(
                            "ADB stream output exceeded maximum allowed {max_bytes} bytes."
                        )));
                    }
                    out.extend_from_slice(&pkt.payload);
                    let ack = AdbPacket::new(adb_cmd::A_OKAY, local_id, remote_id, Vec::new());
                    self.write_pkt(&ack).await?;
                }
                adb_cmd::A_CLSE if pkt.header.arg1 == local_id || pkt.header.arg1 == 0 => {
                    let close_reply =
                        AdbPacket::new(adb_cmd::A_CLSE, local_id, remote_id, Vec::new());
                    let _ = self.write_pkt(&close_reply).await;
                    return Ok(out);
                }
                adb_cmd::A_OKAY => {}
                other => {
                    return Err(AegisError::invalid_input(format!(
                        "Unexpected ADB stream command 0x{other:08x}."
                    )));
                }
            }
        }
    }

    /// Runs a raw binary `exec:<command>` stream (no CRLF translation).
    pub async fn exec_raw(&mut self, command: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let (local_id, remote_id) = self.open_stream(&format!("exec:{command}")).await?;
        self.read_stream_to_close(local_id, remote_id, max_bytes)
            .await
    }

    /// Executes a staged APK/XAPK/APKM install plan via `shell_exec`.
    pub async fn install_staged_plan(&mut self, plan: &PackageBundlePlan) -> Result<String> {
        let create_step = plan
            .install_steps
            .iter()
            .find(|s| s.phase == "create")
            .ok_or_else(|| AegisError::invalid_manifest("Install plan missing create step."))?;
        let create_out = self.shell_exec(&create_step.command).await?;
        let session_id = parse_install_session_id(&create_out)?;

        for step in plan.install_steps.iter().filter(|s| s.phase == "write") {
            let cmd = step.command.replace("<session>", &session_id);
            let write_out = self.shell_exec(&cmd).await?;
            if write_out.to_ascii_lowercase().contains("failure") {
                let _ = self
                    .shell_exec(&format!("pm install-abandon {session_id}"))
                    .await;
                return Err(AegisError::process_failed(format!(
                    "pm install-write failed: {write_out}"
                )));
            }
        }

        let commit_out = self
            .shell_exec(&format!("pm install-commit {session_id}"))
            .await?;
        if !commit_out.to_ascii_lowercase().contains("success") {
            return Err(AegisError::process_failed(format!(
                "pm install-commit failed: {commit_out}"
            )));
        }
        Ok(commit_out)
    }
}

/// Extracts numeric install session ID from `Success: created install session [12345]`.
pub fn parse_install_session_id(output: &str) -> Result<String> {
    let start = output.find('[').ok_or_else(|| {
        AegisError::process_failed(format!(
            "Could not find install session ID in pm output: '{output}'."
        ))
    })?;
    let end = output[start + 1..].find(']').ok_or_else(|| {
        AegisError::process_failed(format!(
            "Malformed install session ID in pm output: '{output}'."
        ))
    })?;
    let id = output[start + 1..start + 1 + end].trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AegisError::process_failed(format!(
            "Invalid numeric install session ID '{id}'."
        )));
    }
    Ok(id.to_owned())
}

#[async_trait]
impl AdbClient for TcpAdbClient {
    async fn connect(&mut self) -> Result<String> {
        let connect_timeout = Duration::from_millis(self.config.connect_timeout_ms);
        let stream = tokio::time::timeout(connect_timeout, TcpStream::connect(&self.addr))
            .await
            .map_err(|_| adb_timeout_err(format!("Timed out connecting to ADB at {}.", self.addr)))?
            .map_err(|err| {
                AegisError::new(
                    AegisErrorCode::ADB_TIMEOUT,
                    format!("Failed to connect to ADB at {}: {err}", self.addr),
                    true,
                    Some(
                        "Confirm the guest VM is running and listening on the ADB port.".to_owned(),
                    ),
                )
            })?;
        self.stream = Some(stream);

        let banner = b"host::features=shell_v2,cmd\0".to_vec();
        let cnxn = AdbPacket::new(
            adb_cmd::A_CNXN,
            adb_cmd::A_VERSION,
            self.config.max_data,
            banner,
        );
        self.write_pkt(&cnxn).await?;

        let reply = self.read_pkt().await?;
        match reply.header.command {
            adb_cmd::A_CNXN => {
                self.peer_max_data = reply.header.arg1.clamp(4096, adb_cmd::A_MAXDATA);
                let peer = String::from_utf8_lossy(&reply.payload)
                    .trim_end_matches('\0')
                    .to_owned();
                self.peer_banner = Some(peer.clone());
                Ok(peer)
            }
            adb_cmd::A_AUTH => Err(AegisError::new(
                AegisErrorCode::PROCESS_FAILED,
                "ADB daemon requested RSA key authentication (AUTH).",
                true,
                Some("Authorize this host ADB key inside the guest or enable unauthenticated loopback test mode.".to_owned()),
            )),
            other => Err(AegisError::invalid_input(format!(
                "Unexpected ADB CNXN response 0x{other:08x}."
            ))),
        }
    }

    async fn list_devices(&mut self) -> Result<Vec<DeviceInfo>> {
        if self.stream.is_none() {
            return Ok(Vec::new());
        }
        let state = if self.peer_banner.is_some() {
            "device"
        } else {
            "offline"
        };
        Ok(vec![DeviceInfo {
            serial: self.addr.clone(),
            state: state.to_owned(),
            banner: self.peer_banner.clone(),
        }])
    }

    async fn shell_exec(&mut self, command: &str) -> Result<String> {
        let (local_id, remote_id) = self.open_stream(&format!("shell:{command}")).await?;
        let bytes = self
            .read_stream_to_close(local_id, remote_id, self.config.max_response_bytes)
            .await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn push_file(
        &mut self,
        remote_path: &str,
        data: &[u8],
        mode: u32,
        mtime: u32,
    ) -> Result<()> {
        let (local_id, remote_id) = self.open_stream("sync:").await?;

        let send_frame = encode_sync_send(remote_path, mode)?;
        send_wrte_and_wait_okay(self, local_id, remote_id, send_frame).await?;

        for chunk in data.chunks(adb_cmd::SYNC_DATA_MAX) {
            let data_frame = encode_sync_data(chunk)?;
            send_wrte_and_wait_okay(self, local_id, remote_id, data_frame).await?;
        }

        let done_frame = encode_sync_done(mtime);
        send_wrte_and_wait_okay(self, local_id, remote_id, done_frame).await?;

        // Wait for SYNC OKAY or FAIL status inside WRTE payload.
        let status_bytes = read_sync_response(self, local_id, remote_id).await?;
        if status_bytes.len() < 8 {
            return Err(AegisError::invalid_input(
                "Malformed short ADB SYNC status response.",
            ));
        }
        let tag: [u8; 4] = [
            status_bytes[0],
            status_bytes[1],
            status_bytes[2],
            status_bytes[3],
        ];
        if tag == adb_cmd::SYNC_FAIL {
            let msg_len = u32::from_le_bytes([
                status_bytes[4],
                status_bytes[5],
                status_bytes[6],
                status_bytes[7],
            ]) as usize;
            let msg = status_bytes
                .get(8..8 + msg_len)
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .unwrap_or_else(|| "unknown remote error".to_owned());
            let _ = send_wrte_and_wait_okay(self, local_id, remote_id, encode_sync_quit()).await;
            let clse = AdbPacket::new(adb_cmd::A_CLSE, local_id, remote_id, Vec::new());
            let _ = self.write_pkt(&clse).await;
            return Err(AegisError::process_failed(format!(
                "ADB SYNC push failed for '{remote_path}': {msg}"
            )));
        }
        if tag != adb_cmd::SYNC_OKAY {
            return Err(AegisError::invalid_input(format!(
                "Unexpected ADB SYNC response tag: {:?}.",
                String::from_utf8_lossy(&tag)
            )));
        }

        let _ = send_wrte_and_wait_okay(self, local_id, remote_id, encode_sync_quit()).await;
        let clse = AdbPacket::new(adb_cmd::A_CLSE, local_id, remote_id, Vec::new());
        let _ = self.write_pkt(&clse).await;
        Ok(())
    }

    async fn screencap_png(&mut self) -> Result<ScreenCapture> {
        let bytes = self
            .exec_raw("screencap -p", self.config.max_response_bytes)
            .await?;
        ScreenCapture::from_png_bytes(
            bytes,
            self.config.max_response_bytes,
            Utc::now().to_rfc3339(),
        )
    }

    async fn disconnect(&mut self) -> Result<()> {
        if let Some(mut stream) = self.stream.take() {
            let _ = stream.shutdown().await;
        }
        self.peer_banner = None;
        Ok(())
    }
}

async fn send_wrte_and_wait_okay(
    client: &mut TcpAdbClient,
    local_id: u32,
    remote_id: u32,
    payload: Vec<u8>,
) -> Result<()> {
    let wrte = AdbPacket::new(adb_cmd::A_WRTE, local_id, remote_id, payload);
    client.write_pkt(&wrte).await?;
    let ack = client.read_pkt().await?;
    if ack.header.command != adb_cmd::A_OKAY {
        return Err(AegisError::invalid_input(format!(
            "Expected A_OKAY after WRTE, got 0x{:08x}.",
            ack.header.command
        )));
    }
    Ok(())
}

async fn read_sync_response(
    client: &mut TcpAdbClient,
    local_id: u32,
    remote_id: u32,
) -> Result<Vec<u8>> {
    let mut collected = Vec::new();
    while collected.len() < 8 {
        let pkt = client.read_pkt().await?;
        match pkt.header.command {
            adb_cmd::A_WRTE if pkt.header.arg1 == local_id => {
                collected.extend_from_slice(&pkt.payload);
                let ack = AdbPacket::new(adb_cmd::A_OKAY, local_id, remote_id, Vec::new());
                client.write_pkt(&ack).await?;
            }
            adb_cmd::A_CLSE => break,
            other => {
                return Err(AegisError::invalid_input(format!(
                    "Unexpected command 0x{other:08x} waiting for SYNC response."
                )));
            }
        }
    }
    // If FAIL carries a message split across a follow-up WRTE, read remaining bytes.
    if collected.len() >= 8 && collected[0..4] == adb_cmd::SYNC_FAIL {
        let needed =
            8 + u32::from_le_bytes([collected[4], collected[5], collected[6], collected[7]])
                as usize;
        while collected.len() < needed {
            let pkt = client.read_pkt().await?;
            if pkt.header.command == adb_cmd::A_WRTE {
                collected.extend_from_slice(&pkt.payload);
                let ack = AdbPacket::new(adb_cmd::A_OKAY, local_id, remote_id, Vec::new());
                client.write_pkt(&ack).await?;
            } else {
                break;
            }
        }
    }
    Ok(collected)
}

fn adb_timeout_err(message: impl Into<String>) -> AegisError {
    AegisError::new(
        AegisErrorCode::ADB_TIMEOUT,
        message,
        true,
        Some("Verify the guest ADB daemon is responsive and retry.".to_owned()),
    )
}
