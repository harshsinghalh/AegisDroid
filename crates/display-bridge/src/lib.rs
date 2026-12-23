//! Display surface negotiation, DXGI shared-texture metadata contract,
//! 2D software framebuffer fallback, and 60/90/120/144 Hz frame pacer.

pub mod dxgi;
pub mod framebuffer;
pub mod pacer;
pub mod types;

pub use dxgi::{DxgiSharedSurfaceDesc, PixelFormat};
pub use framebuffer::{DirtyRect, FramebufferError, SoftwareFramebuffer2d};
pub use pacer::{FramePacer, FrameTelemetry};
pub use types::{
    BackendNegotiator, GraphicsMode, HostGraphicsCapabilities, NegotiatedBackend, RefreshRate,
};
