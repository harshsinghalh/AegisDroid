use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::dxgi::PixelFormat;

/// Bounding rectangle marking a modified region in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Errors produced by [`SoftwareFramebuffer2d`] bounds and stride checks.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FramebufferError {
    #[error("framebuffer dimensions must be non-zero (got {width}x{height})")]
    ZeroDimensions { width: u32, height: u32 },
    #[error("framebuffer buffer size overflow for {width}x{height}")]
    SizeOverflow { width: u32, height: u32 },
    #[error("blit rectangle ({x},{y},{width}x{height}) exceeds surface {surface_w}x{surface_h}")]
    OutOfBounds {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        surface_w: u32,
        surface_h: u32,
    },
    #[error("source stride {src_stride} is smaller than row bytes {min_row_bytes}")]
    InvalidSourceStride {
        src_stride: usize,
        min_row_bytes: usize,
    },
    #[error("source buffer too short: need {required} bytes, got {actual}")]
    SourceTooShort { required: usize, actual: usize },
}

/// CPU-backed RGBA8/BGRA8 framebuffer used when hardware GPU presentation is unavailable.
#[derive(Debug, Clone)]
pub struct SoftwareFramebuffer2d {
    width: u32,
    height: u32,
    stride: usize,
    format: PixelFormat,
    pixels: Vec<u8>,
    dirty_rects: Vec<DirtyRect>,
}

impl SoftwareFramebuffer2d {
    /// Allocates a zeroed framebuffer of `width x height` pixels.
    pub fn new(width: u32, height: u32, format: PixelFormat) -> Result<Self, FramebufferError> {
        let (stride, total) = compute_layout(width, height, format)?;
        Ok(Self {
            width,
            height,
            stride,
            format,
            pixels: vec![0u8; total],
            dirty_rects: Vec::new(),
        })
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub const fn stride_bytes(&self) -> usize {
        self.stride
    }

    #[must_use]
    pub const fn format(&self) -> PixelFormat {
        self.format
    }

    /// Returns an immutable view of the packed pixel bytes.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Fills the entire framebuffer with a 4-byte pixel value and marks the full surface dirty.
    pub fn clear(&mut self, pixel: [u8; 4]) {
        for chunk in self.pixels.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&pixel);
        }
        self.dirty_rects.clear();
        self.dirty_rects.push(DirtyRect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        });
    }

    /// Copies a rectangular region from `src` (with explicit `src_stride`) into `(dst_x, dst_y)`.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rect(
        &mut self,
        dst_x: u32,
        dst_y: u32,
        width: u32,
        height: u32,
        src: &[u8],
        src_stride: usize,
    ) -> Result<(), FramebufferError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let end_x = dst_x
            .checked_add(width)
            .ok_or(FramebufferError::OutOfBounds {
                x: dst_x,
                y: dst_y,
                width,
                height,
                surface_w: self.width,
                surface_h: self.height,
            })?;
        let end_y = dst_y
            .checked_add(height)
            .ok_or(FramebufferError::OutOfBounds {
                x: dst_x,
                y: dst_y,
                width,
                height,
                surface_w: self.width,
                surface_h: self.height,
            })?;
        if end_x > self.width || end_y > self.height {
            return Err(FramebufferError::OutOfBounds {
                x: dst_x,
                y: dst_y,
                width,
                height,
                surface_w: self.width,
                surface_h: self.height,
            });
        }

        let bpp = self.format.bytes_per_pixel();
        let row_bytes = (width as usize)
            .checked_mul(bpp)
            .ok_or(FramebufferError::SizeOverflow { width, height })?;
        if src_stride < row_bytes {
            return Err(FramebufferError::InvalidSourceStride {
                src_stride,
                min_row_bytes: row_bytes,
            });
        }
        let required = (height as usize)
            .saturating_sub(1)
            .checked_mul(src_stride)
            .and_then(|v| v.checked_add(row_bytes))
            .ok_or(FramebufferError::SizeOverflow { width, height })?;
        if src.len() < required {
            return Err(FramebufferError::SourceTooShort {
                required,
                actual: src.len(),
            });
        }

        for row in 0..(height as usize) {
            let src_start = row * src_stride;
            let dst_start = ((dst_y as usize) + row) * self.stride + (dst_x as usize) * bpp;
            self.pixels[dst_start..dst_start + row_bytes]
                .copy_from_slice(&src[src_start..src_start + row_bytes]);
        }

        self.dirty_rects.push(DirtyRect {
            x: dst_x,
            y: dst_y,
            width,
            height,
        });
        Ok(())
    }

    /// Reads a single pixel at `(x, y)` or returns `None` if out of bounds.
    #[must_use]
    pub fn pixel_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let bpp = self.format.bytes_per_pixel();
        let offset = (y as usize) * self.stride + (x as usize) * bpp;
        let slice = self.pixels.get(offset..offset + 4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    /// Resizes the framebuffer, preserving overlapping top-left pixels and clearing new areas.
    pub fn resize(&mut self, new_width: u32, new_height: u32) -> Result<(), FramebufferError> {
        let (new_stride, new_total) = compute_layout(new_width, new_height, self.format)?;
        let mut new_pixels = vec![0u8; new_total];
        let copy_w = self.width.min(new_width) as usize;
        let copy_h = self.height.min(new_height) as usize;
        let copy_row_bytes = copy_w * self.format.bytes_per_pixel();

        for row in 0..copy_h {
            let src_off = row * self.stride;
            let dst_off = row * new_stride;
            new_pixels[dst_off..dst_off + copy_row_bytes]
                .copy_from_slice(&self.pixels[src_off..src_off + copy_row_bytes]);
        }

        self.width = new_width;
        self.height = new_height;
        self.stride = new_stride;
        self.pixels = new_pixels;
        self.dirty_rects.clear();
        self.dirty_rects.push(DirtyRect {
            x: 0,
            y: 0,
            width: new_width,
            height: new_height,
        });
        Ok(())
    }

    /// Drains accumulated dirty rectangles since the last present.
    pub fn take_dirty_rects(&mut self) -> Vec<DirtyRect> {
        std::mem::take(&mut self.dirty_rects)
    }
}

fn compute_layout(
    width: u32,
    height: u32,
    format: PixelFormat,
) -> Result<(usize, usize), FramebufferError> {
    if width == 0 || height == 0 {
        return Err(FramebufferError::ZeroDimensions { width, height });
    }
    let bpp = format.bytes_per_pixel();
    let stride = (width as usize)
        .checked_mul(bpp)
        .ok_or(FramebufferError::SizeOverflow { width, height })?;
    let total = stride
        .checked_mul(height as usize)
        .ok_or(FramebufferError::SizeOverflow { width, height })?;
    Ok((stride, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_blit_resize_and_dirty_rects_work() {
        let Ok(mut fb) = SoftwareFramebuffer2d::new(8, 8, PixelFormat::Rgba8Unorm) else {
            panic!("failed to allocate 8x8 framebuffer");
        };
        fb.clear([10, 20, 30, 255]);
        assert_eq!(fb.pixel_at(0, 0), Some([10, 20, 30, 255]));
        assert_eq!(fb.take_dirty_rects().len(), 1);

        // 2x2 patch with padded stride (12 bytes per row, 8 used)
        let patch = [
            255, 0, 0, 255, 0, 255, 0, 255, 99, 99, 99, 99, 0, 0, 255, 255, 255, 255, 255, 255, 88,
            88, 88, 88,
        ];
        assert_eq!(fb.blit_rect(2, 3, 2, 2, &patch, 12), Ok(()));
        assert_eq!(fb.pixel_at(2, 3), Some([255, 0, 0, 255]));
        assert_eq!(fb.pixel_at(3, 3), Some([0, 255, 0, 255]));
        assert_eq!(fb.pixel_at(2, 4), Some([0, 0, 255, 255]));
        assert_eq!(fb.pixel_at(3, 4), Some([255, 255, 255, 255]));
        assert_eq!(fb.pixel_at(1, 3), Some([10, 20, 30, 255]));
        assert_eq!(
            fb.take_dirty_rects(),
            vec![DirtyRect {
                x: 2,
                y: 3,
                width: 2,
                height: 2
            }]
        );

        assert_eq!(fb.resize(12, 10), Ok(()));
        assert_eq!(fb.pixel_at(2, 3), Some([255, 0, 0, 255]));
        assert_eq!(fb.pixel_at(11, 9), Some([0, 0, 0, 0]));
    }

    #[test]
    fn bounds_and_stride_checks_reject_invalid_blits() {
        let Ok(mut fb) = SoftwareFramebuffer2d::new(4, 4, PixelFormat::Bgra8Unorm) else {
            panic!("failed to allocate 4x4 framebuffer");
        };
        assert_eq!(
            fb.blit_rect(3, 0, 2, 1, &[0u8; 8], 8),
            Err(FramebufferError::OutOfBounds {
                x: 3,
                y: 0,
                width: 2,
                height: 1,
                surface_w: 4,
                surface_h: 4
            })
        );
        assert_eq!(
            fb.blit_rect(0, 0, 2, 1, &[0u8; 8], 4),
            Err(FramebufferError::InvalidSourceStride {
                src_stride: 4,
                min_row_bytes: 8
            })
        );
        assert_eq!(
            fb.blit_rect(0, 0, 2, 2, &[0u8; 12], 8),
            Err(FramebufferError::SourceTooShort {
                required: 16,
                actual: 12
            })
        );
    }
}
