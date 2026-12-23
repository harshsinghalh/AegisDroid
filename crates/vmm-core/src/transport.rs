use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

use crate::error::{AegisError, Result};
use crate::overlay::write_json_atomic;

/// Persisted loopback control endpoint metadata (`127.0.0.1` + random `u64` LE token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopbackControlInfo {
    pub port: u16,
    pub token: u64,
}

/// Loopback TCP listener authenticating clients via an 8-byte little-endian session token
/// before accepting control commands (matching the `serapis` supervisor transport pattern).
pub struct LoopbackControlServer {
    listener: TcpListener,
    info: LoopbackControlInfo,
}

impl LoopbackControlServer {
    /// Binds `127.0.0.1:0` and generates a random `u64` session token from OS entropy via UUIDv4.
    pub async fn bind() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let bytes = *Uuid::new_v4().as_bytes();
        let token = u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);
        Ok(Self {
            listener,
            info: LoopbackControlInfo { port, token },
        })
    }

    #[must_use]
    pub const fn info(&self) -> &LoopbackControlInfo {
        &self.info
    }

    /// Writes port and token atomically to `control_path`. On Unix, restricts file mode to `0600`.
    pub fn write_control_file(&self, control_path: &Path) -> Result<()> {
        write_json_atomic(control_path, &self.info)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(control_path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    /// Accepts one connection and validates its LE `u64` session token before `deadline`.
    pub async fn accept_authenticated(&self, deadline: Duration) -> Result<TcpStream> {
        let (mut stream, _) = tokio::time::timeout(deadline, self.listener.accept())
            .await
            .map_err(|_| AegisError::process_failed("loopback control accept timed out"))??;

        let mut token_buf = [0u8; 8];
        tokio::time::timeout(deadline, stream.read_exact(&mut token_buf))
            .await
            .map_err(|_| AegisError::process_failed("loopback control token read timed out"))??;

        let presented = u64::from_le_bytes(token_buf);
        if !constant_time_eq_u64(presented, self.info.token) {
            let _ = stream.write_all(&[0u8]).await;
            return Err(AegisError::process_failed(
                "loopback control token rejected",
            ));
        }
        stream.write_all(&[1u8]).await?;
        Ok(stream)
    }
}

/// Connects to `127.0.0.1:info.port` and sends the LE `u64` session token within `deadline`.
pub async fn authenticate_loopback_client(
    info: &LoopbackControlInfo,
    deadline: Duration,
) -> Result<TcpStream> {
    let mut stream = tokio::time::timeout(deadline, TcpStream::connect(("127.0.0.1", info.port)))
        .await
        .map_err(|_| AegisError::process_failed("loopback control connect timed out"))??;

    tokio::time::timeout(deadline, stream.write_all(&info.token.to_le_bytes()))
        .await
        .map_err(|_| AegisError::process_failed("loopback control token send timed out"))??;

    let mut ack = [0u8; 1];
    tokio::time::timeout(deadline, stream.read_exact(&mut ack))
        .await
        .map_err(|_| AegisError::process_failed("loopback control ack timed out"))??;

    if ack[0] != 1 {
        return Err(AegisError::process_failed(
            "loopback control server rejected token",
        ));
    }
    Ok(stream)
}

fn constant_time_eq_u64(a: u64, b: u64) -> bool {
    let diff = a ^ b;
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn authenticates_valid_token_and_rejects_bad_token()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let server = LoopbackControlServer::bind().await?;
        let info = server.info().clone();
        let timeout = Duration::from_secs(2);

        let dir = tempfile::tempdir()?;
        let ctrl_file = dir.path().join("control.json");
        server.write_control_file(&ctrl_file)?;
        assert!(ctrl_file.is_file());

        // Valid token succeeds and exchanges bytes.
        let client_fut = async {
            let mut s = authenticate_loopback_client(&info, timeout).await?;
            s.write_all(b"ping").await?;
            Ok::<_, AegisError>(())
        };
        let server_fut = async {
            let mut s = server.accept_authenticated(timeout).await?;
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).await?;
            assert_eq!(&buf, b"ping");
            Ok::<_, AegisError>(())
        };
        tokio::try_join!(client_fut, server_fut)?;

        // Bad token is rejected.
        let bad = LoopbackControlInfo {
            port: info.port,
            token: info.token.wrapping_add(1),
        };
        let bad_client = authenticate_loopback_client(&bad, timeout);
        let bad_server = server.accept_authenticated(timeout);
        let (c_res, s_res) = tokio::join!(bad_client, bad_server);
        assert!(c_res.is_err());
        assert!(s_res.is_err());
        Ok(())
    }
}
