use serde::{Deserialize, Serialize};

/// Target display refresh cap for guest frame pacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RefreshRate {
    #[default]
    Hz60,
    Hz90,
    Hz120,
    Hz144,
}

impl RefreshRate {
    /// Returns the numeric refresh rate in frames per second.
    #[must_use]
    pub const fn as_hz(self) -> u32 {
        match self {
            Self::Hz60 => 60,
            Self::Hz90 => 90,
            Self::Hz120 => 120,
            Self::Hz144 => 144,
        }
    }

    /// Returns the target frame budget in milliseconds.
    #[must_use]
    pub fn target_frame_time_ms(self) -> f64 {
        1000.0 / f64::from(self.as_hz())
    }
}

/// Requested or active guest-to-host graphics presentation backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphicsMode {
    #[default]
    Auto,
    VulkanGfxstream,
    Dx12Angle,
    Software2d,
}

/// Host graphics backend capabilities probed before VM startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostGraphicsCapabilities {
    pub vulkan_gfxstream_available: bool,
    pub dx12_angle_available: bool,
    pub dxgi_shared_handle_supported: bool,
    pub adapter_name: Option<String>,
}

impl HostGraphicsCapabilities {
    /// Conservative capabilities representing a host without hardware GPU acceleration.
    #[must_use]
    pub fn software_only() -> Self {
        Self {
            vulkan_gfxstream_available: false,
            dx12_angle_available: false,
            dxgi_shared_handle_supported: false,
            adapter_name: None,
        }
    }
}

/// Result of negotiating a requested [`GraphicsMode`] against host capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NegotiatedBackend {
    pub requested: GraphicsMode,
    pub active_backend: GraphicsMode,
    pub degraded: bool,
    pub reason: Option<String>,
}

/// Selects the highest-fidelity available graphics backend, falling back cleanly to 2D software.
pub struct BackendNegotiator;

impl BackendNegotiator {
    /// Negotiates an active backend. Never returns [`GraphicsMode::Auto`] as `active_backend`.
    #[must_use]
    pub fn negotiate(
        requested: GraphicsMode,
        caps: &HostGraphicsCapabilities,
    ) -> NegotiatedBackend {
        match requested {
            GraphicsMode::Auto => {
                if caps.vulkan_gfxstream_available {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::VulkanGfxstream,
                        degraded: false,
                        reason: None,
                    }
                } else if caps.dx12_angle_available {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Dx12Angle,
                        degraded: false,
                        reason: Some(
                            "Vulkan/gfxstream unavailable; selected DirectX 12 ANGLE backend."
                                .to_owned(),
                        ),
                    }
                } else {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Software2d,
                        degraded: true,
                        reason: Some(
                            "No hardware Vulkan/gfxstream or DirectX 12 backend detected; \
                             degraded to 2D software framebuffer."
                                .to_owned(),
                        ),
                    }
                }
            }
            GraphicsMode::VulkanGfxstream => {
                if caps.vulkan_gfxstream_available {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::VulkanGfxstream,
                        degraded: false,
                        reason: None,
                    }
                } else if caps.dx12_angle_available {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Dx12Angle,
                        degraded: true,
                        reason: Some(
                            "Requested Vulkan/gfxstream backend is unavailable; fell back to \
                             DirectX 12 ANGLE."
                                .to_owned(),
                        ),
                    }
                } else {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Software2d,
                        degraded: true,
                        reason: Some(
                            "Requested Vulkan/gfxstream backend is unavailable (on Windows this \
                             requires external gfxstream_backend.lib + aemu); fell back to 2D \
                             software framebuffer."
                                .to_owned(),
                        ),
                    }
                }
            }
            GraphicsMode::Dx12Angle => {
                if caps.dx12_angle_available {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Dx12Angle,
                        degraded: false,
                        reason: None,
                    }
                } else {
                    NegotiatedBackend {
                        requested,
                        active_backend: GraphicsMode::Software2d,
                        degraded: true,
                        reason: Some(
                            "Requested DirectX 12 ANGLE backend is unavailable; fell back to 2D \
                             software framebuffer."
                                .to_owned(),
                        ),
                    }
                }
            }
            GraphicsMode::Software2d => NegotiatedBackend {
                requested,
                active_backend: GraphicsMode::Software2d,
                degraded: false,
                reason: Some("2D software framebuffer explicitly selected.".to_owned()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_rate_values_and_budgets_match_expected() {
        assert_eq!(RefreshRate::Hz60.as_hz(), 60);
        assert_eq!(RefreshRate::Hz90.as_hz(), 90);
        assert_eq!(RefreshRate::Hz120.as_hz(), 120);
        assert_eq!(RefreshRate::Hz144.as_hz(), 144);
        assert!((RefreshRate::Hz60.target_frame_time_ms() - 16.666_666_6).abs() < 1e-4);
        assert!((RefreshRate::Hz120.target_frame_time_ms() - 8.333_333_3).abs() < 1e-4);
    }

    #[test]
    fn backend_negotiator_degrades_gracefully() {
        let none = HostGraphicsCapabilities::software_only();
        let auto = BackendNegotiator::negotiate(GraphicsMode::Auto, &none);
        assert_eq!(auto.active_backend, GraphicsMode::Software2d);
        assert!(auto.degraded);
        assert!(auto.reason.is_some());

        let forced_dx12 = BackendNegotiator::negotiate(GraphicsMode::Dx12Angle, &none);
        assert_eq!(forced_dx12.active_backend, GraphicsMode::Software2d);
        assert!(forced_dx12.degraded);

        let explicit_2d = BackendNegotiator::negotiate(GraphicsMode::Software2d, &none);
        assert_eq!(explicit_2d.active_backend, GraphicsMode::Software2d);
        assert!(!explicit_2d.degraded);
    }
}
