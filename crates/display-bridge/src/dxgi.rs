use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Pixel layout of a shared surface or 2D software framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PixelFormat {
    #[default]
    Rgba8Unorm,
    Bgra8Unorm,
}

impl PixelFormat {
    /// Bytes occupied by a single pixel in packed linear layout.
    #[must_use]
    pub const fn bytes_per_pixel(self) -> usize {
        4
    }
}

/// Errors returned when validating a DXGI shared surface descriptor.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DxgiDescriptorError {
    #[error("surface dimensions must be non-zero (got {width}x{height})")]
    ZeroDimensions { width: u32, height: u32 },
    #[error("row stride {stride} is smaller than minimum width bytes {min_stride}")]
    InvalidStride { stride: u32, min_stride: u32 },
    #[error("surface byte size overflow for {width}x{height} (stride {stride})")]
    SizeOverflow {
        width: u32,
        height: u32,
        stride: u32,
    },
    #[error("DXGI shared NT handle cannot be zero when marked shared")]
    NullSharedHandle,
}

/// Cross-platform descriptor for a DXGI shared swapchain/texture surface.
///
/// On Windows, `shared_nt_handle` holds the exported NT handle value (`u64`) paired
/// with [`OwnedDxgiHandle`] for deterministic `CloseHandle` teardown. On non-Windows
/// platforms, descriptors carry metadata only and never pretend a live DXGI handle exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DxgiSharedSurfaceDesc {
    pub width: u32,
    pub height: u32,
    pub stride_bytes: u32,
    pub format: PixelFormat,
    pub adapter_luid: u64,
    pub shared_nt_handle: Option<u64>,
    pub keyed_mutex_enabled: bool,
    pub fence_value: u64,
}

impl DxgiSharedSurfaceDesc {
    /// Validates dimensions, row stride, byte-size overflow, and non-null shared handle.
    pub fn validate(&self) -> Result<(), DxgiDescriptorError> {
        if self.width == 0 || self.height == 0 {
            return Err(DxgiDescriptorError::ZeroDimensions {
                width: self.width,
                height: self.height,
            });
        }
        let bpp = u32::try_from(self.format.bytes_per_pixel()).map_err(|_| {
            DxgiDescriptorError::SizeOverflow {
                width: self.width,
                height: self.height,
                stride: self.stride_bytes,
            }
        })?;
        let min_stride = self
            .width
            .checked_mul(bpp)
            .ok_or(DxgiDescriptorError::SizeOverflow {
                width: self.width,
                height: self.height,
                stride: self.stride_bytes,
            })?;
        if self.stride_bytes < min_stride {
            return Err(DxgiDescriptorError::InvalidStride {
                stride: self.stride_bytes,
                min_stride,
            });
        }
        self.stride_bytes
            .checked_mul(self.height)
            .ok_or(DxgiDescriptorError::SizeOverflow {
                width: self.width,
                height: self.height,
                stride: self.stride_bytes,
            })?;
        if matches!(self.shared_nt_handle, Some(0)) {
            return Err(DxgiDescriptorError::NullSharedHandle);
        }
        Ok(())
    }

    /// Computes total linear buffer size in bytes after validation.
    pub fn byte_len(&self) -> Result<usize, DxgiDescriptorError> {
        self.validate()?;
        let total = u64::from(self.stride_bytes) * u64::from(self.height);
        usize::try_from(total).map_err(|_| DxgiDescriptorError::SizeOverflow {
            width: self.width,
            height: self.height,
            stride: self.stride_bytes,
        })
    }
}

/// Owned Windows NT handle wrapper for DXGI shared resources.
/// Closes the underlying handle on [`Drop`].
#[cfg(windows)]
#[derive(Debug)]
pub struct OwnedDxgiHandle {
    raw: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for OwnedDxgiHandle {}

#[cfg(windows)]
impl OwnedDxgiHandle {
    /// Wraps a non-null, non-invalid NT handle returned by `IDXGIResource1::CreateSharedHandle`.
    ///
    /// # Safety
    /// Caller must transfer exclusive ownership of a valid Windows NT handle to this wrapper.
    pub unsafe fn from_raw(
        raw: windows_sys::Win32::Foundation::HANDLE,
    ) -> Result<Self, DxgiDescriptorError> {
        if raw.is_null() || raw == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return Err(DxgiDescriptorError::NullSharedHandle);
        }
        Ok(Self { raw })
    }

    /// Returns the raw handle value for descriptor serialization or interop.
    #[must_use]
    pub fn as_u64(&self) -> u64 {
        self.raw as usize as u64
    }
}

#[cfg(windows)]
impl Drop for OwnedDxgiHandle {
    fn drop(&mut self) {
        if !self.raw.is_null() && self.raw != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            // SAFETY: ownership transferred via from_raw; handle is valid and closed once.
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.raw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_descriptor_passes_and_calculates_bytes() {
        let desc = DxgiSharedSurfaceDesc {
            width: 1280,
            height: 720,
            stride_bytes: 1280 * 4,
            format: PixelFormat::Bgra8Unorm,
            adapter_luid: 0x1234,
            shared_nt_handle: Some(42),
            keyed_mutex_enabled: true,
            fence_value: 7,
        };
        assert_eq!(desc.byte_len(), Ok(1280 * 720 * 4));
    }

    #[test]
    fn invalid_descriptors_are_rejected() {
        let zero = DxgiSharedSurfaceDesc {
            width: 0,
            height: 720,
            stride_bytes: 0,
            format: PixelFormat::Rgba8Unorm,
            adapter_luid: 0,
            shared_nt_handle: None,
            keyed_mutex_enabled: false,
            fence_value: 0,
        };
        assert_eq!(
            zero.validate(),
            Err(DxgiDescriptorError::ZeroDimensions {
                width: 0,
                height: 720
            })
        );

        let bad_stride = DxgiSharedSurfaceDesc {
            width: 64,
            height: 64,
            stride_bytes: 128,
            format: PixelFormat::Rgba8Unorm,
            adapter_luid: 0,
            shared_nt_handle: None,
            keyed_mutex_enabled: false,
            fence_value: 0,
        };
        assert_eq!(
            bad_stride.validate(),
            Err(DxgiDescriptorError::InvalidStride {
                stride: 128,
                min_stride: 256
            })
        );

        let null_handle = DxgiSharedSurfaceDesc {
            width: 64,
            height: 64,
            stride_bytes: 256,
            format: PixelFormat::Rgba8Unorm,
            adapter_luid: 0,
            shared_nt_handle: Some(0),
            keyed_mutex_enabled: false,
            fence_value: 0,
        };
        assert_eq!(
            null_handle.validate(),
            Err(DxgiDescriptorError::NullSharedHandle)
        );
    }
}
