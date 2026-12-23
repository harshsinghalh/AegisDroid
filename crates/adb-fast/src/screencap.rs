use serde::{Deserialize, Serialize};
use vmm_core::error::{AegisError, Result};

/// Standard 8-byte PNG signature.
pub const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// Default maximum capture payload (64 MiB) guarding against runaway guest output.
pub const DEFAULT_MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;

/// Maximum sanity dimension for captured frames.
pub const MAX_CAPTURE_DIMENSION: u32 = 16_384;

/// Pixel container format of a captured frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenCaptureFormat {
    #[serde(rename = "png")]
    Png,
    #[serde(rename = "raw")]
    RawBgra,
}

/// Captured guest display frame with verified dimensions and format metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenCapture {
    pub width: u32,
    pub height: u32,
    pub format: ScreenCaptureFormat,
    pub captured_at: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub bytes: Vec<u8>,
}

impl ScreenCapture {
    /// Validates a PNG byte buffer (signature, IHDR chunk, dimensions, size cap).
    pub fn from_png_bytes(
        bytes: Vec<u8>,
        max_bytes: usize,
        captured_at: impl Into<String>,
    ) -> Result<Self> {
        if bytes.len() > max_bytes {
            return Err(AegisError::invalid_input(format!(
                "PNG screencap payload ({} bytes) exceeds maximum allowed {max_bytes} bytes.",
                bytes.len()
            )));
        }
        let (width, height) = parse_png_dimensions(&bytes)?;
        Ok(Self {
            width,
            height,
            format: ScreenCaptureFormat::Png,
            captured_at: captured_at.into(),
            bytes,
        })
    }

    /// Parses an Android raw `screencap` frame (`u32 width, u32 height, u32 pixel_format[, u32 dataspace]` + pixels).
    ///
    /// Accepts `pixel_format == 1` (`RGBA_8888`) or `5` (`BGRA_8888`), normalizing into a
    /// verified `ScreenCaptureFormat::RawBgra` buffer (`RGBA` channel bytes are swapped to `BGRA`
    /// when `pixel_format == 1` so downstream consumers receive a consistent channel order).
    pub fn from_raw_screencap(
        bytes: Vec<u8>,
        max_bytes: usize,
        captured_at: impl Into<String>,
    ) -> Result<Self> {
        if bytes.len() > max_bytes {
            return Err(AegisError::invalid_input(format!(
                "Raw screencap payload ({} bytes) exceeds maximum allowed {max_bytes} bytes.",
                bytes.len()
            )));
        }
        if bytes.len() < 12 {
            return Err(AegisError::invalid_input(
                "Raw screencap buffer is shorter than the 12-byte Android header.",
            ));
        }

        let width = read_le_u32(&bytes, 0)?;
        let height = read_le_u32(&bytes, 4)?;
        let pixel_format = read_le_u32(&bytes, 8)?;
        validate_dimensions(width, height)?;

        if pixel_format != 1 && pixel_format != 5 {
            return Err(AegisError::invalid_input(format!(
                "Unsupported raw screencap pixel format {pixel_format} (expected 1=RGBA_8888 or 5=BGRA_8888)."
            )));
        }

        let pixel_bytes = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| AegisError::invalid_input("Raw screencap dimensions overflow usize."))?;

        let header_len = if bytes.len() == 12 + pixel_bytes {
            12
        } else if bytes.len() == 16 + pixel_bytes {
            16
        } else {
            return Err(AegisError::invalid_input(format!(
                "Raw screencap byte length {} does not match {width}x{height}x4 (+ 12/16-byte header).",
                bytes.len()
            )));
        };

        let mut pixels = bytes[header_len..].to_vec();
        if pixel_format == 1 {
            // Convert RGBA_8888 to BGRA_8888.
            for chunk in pixels.as_chunks_mut::<4>().0 {
                chunk.swap(0, 2);
            }
        }

        Ok(Self {
            width,
            height,
            format: ScreenCaptureFormat::RawBgra,
            captured_at: captured_at.into(),
            bytes: pixels,
        })
    }

    /// Parses headerless packed BGRA pixel bytes with explicit dimensions.
    pub fn from_raw_bgra(
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        max_bytes: usize,
        captured_at: impl Into<String>,
    ) -> Result<Self> {
        validate_dimensions(width, height)?;
        if bytes.len() > max_bytes {
            return Err(AegisError::invalid_input(format!(
                "Raw BGRA payload ({} bytes) exceeds maximum allowed {max_bytes} bytes.",
                bytes.len()
            )));
        }
        let expected = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| AegisError::invalid_input("Raw BGRA dimensions overflow usize."))?;
        if bytes.len() != expected {
            return Err(AegisError::invalid_input(format!(
                "Raw BGRA length {} does not match expected {expected} bytes for {width}x{height}.",
                bytes.len()
            )));
        }
        Ok(Self {
            width,
            height,
            format: ScreenCaptureFormat::RawBgra,
            captured_at: captured_at.into(),
            bytes,
        })
    }
}

/// Validates PNG signature and extracts `(width, height)` from the opening `IHDR` chunk.
pub fn parse_png_dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() < 24 {
        return Err(AegisError::invalid_input(
            "PNG buffer is too short to contain signature and IHDR chunk.",
        ));
    }
    if bytes[0..8] != PNG_SIGNATURE {
        return Err(AegisError::invalid_input(
            "Invalid PNG signature magic bytes.",
        ));
    }
    let ihdr_len = read_be_u32(bytes, 8)?;
    if ihdr_len != 13 {
        return Err(AegisError::invalid_input(format!(
            "Invalid PNG IHDR chunk length {ihdr_len} (expected 13)."
        )));
    }
    if &bytes[12..16] != b"IHDR" {
        return Err(AegisError::invalid_input("First PNG chunk is not IHDR."));
    }
    let width = read_be_u32(bytes, 16)?;
    let height = read_be_u32(bytes, 20)?;
    validate_dimensions(width, height)?;
    Ok((width, height))
}

fn validate_dimensions(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(AegisError::invalid_input(
            "Screen capture dimensions must be non-zero.",
        ));
    }
    if width > MAX_CAPTURE_DIMENSION || height > MAX_CAPTURE_DIMENSION {
        return Err(AegisError::invalid_input(format!(
            "Screen capture dimensions {width}x{height} exceed limit {MAX_CAPTURE_DIMENSION}."
        )));
    }
    Ok(())
}

fn read_be_u32(buf: &[u8], offset: usize) -> Result<u32> {
    let slice = buf
        .get(offset..offset + 4)
        .ok_or_else(|| AegisError::invalid_input("Unexpected end of buffer reading u32."))?;
    let arr: [u8; 4] = slice
        .try_into()
        .map_err(|_| AegisError::invalid_input("Invalid u32 slice length."))?;
    Ok(u32::from_be_bytes(arr))
}

fn read_le_u32(buf: &[u8], offset: usize) -> Result<u32> {
    let slice = buf
        .get(offset..offset + 4)
        .ok_or_else(|| AegisError::invalid_input("Unexpected end of buffer reading u32."))?;
    let arr: [u8; 4] = slice
        .try_into()
        .map_err(|_| AegisError::invalid_input("Invalid u32 slice length."))?;
    Ok(u32::from_le_bytes(arr))
}
