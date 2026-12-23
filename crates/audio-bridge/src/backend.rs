use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ring::AudioRingError;

/// Host audio endpoint descriptor returned by WASAPI enumeration or headless backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WasapiEndpointInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
}

/// Output stream configuration for bridging guest `virtio-snd` audio to host playback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WasapiOutputConfig {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub buffer_frames: usize,
    pub exclusive_mode: bool,
    pub preferred_endpoint_id: Option<String>,
}

impl Default for WasapiOutputConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000,
            channels: 2,
            buffer_frames: 2048,
            exclusive_mode: false,
            preferred_endpoint_id: None,
        }
    }
}

/// Errors produced by audio backend enumeration or lifecycle operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AudioBackendError {
    #[error("ring buffer error: {0}")]
    Ring(#[from] AudioRingError),
    #[error("audio backend unavailable on this platform: {0}")]
    UnsupportedPlatform(String),
    #[error("WASAPI call failed ({context}): HRESULT 0x{hresult:08x}")]
    WasapiFailed { context: String, hresult: u32 },
    #[error("no active audio render endpoint found")]
    NoOutputDevice,
}

/// Platform audio adapter trait bridging host playback APIs with `PcmRingBuffer`.
pub trait AudioBackend: Send + Sync {
    /// Human-readable backend identifier (`"wasapi"` or `"headless-sink"`).
    fn name(&self) -> &'static str;

    /// Lists available playback endpoints on the current host.
    fn list_endpoints(&self) -> Result<Vec<WasapiEndpointInfo>, AudioBackendError>;

    /// Validates that the requested output config can be opened cleanly.
    fn validate_config(&self, config: &WasapiOutputConfig) -> Result<(), AudioBackendError> {
        if config.sample_rate_hz == 0 {
            return Err(AudioBackendError::Ring(AudioRingError::InvalidSampleRate));
        }
        if config.channels == 0 || config.channels > 8 {
            return Err(AudioBackendError::Ring(AudioRingError::InvalidChannels(
                config.channels,
            )));
        }
        if config.buffer_frames < 2 || !config.buffer_frames.is_power_of_two() {
            return Err(AudioBackendError::Ring(
                AudioRingError::InvalidFrameCapacity(config.buffer_frames),
            ));
        }
        Ok(())
    }
}

/// Honest non-Windows audio sink used on Linux tests and headless builds.
/// Reports no physical audio device rather than fabricating WASAPI endpoints.
#[derive(Debug, Default)]
pub struct HeadlessSinkBackend;

impl AudioBackend for HeadlessSinkBackend {
    fn name(&self) -> &'static str {
        "headless-sink"
    }

    fn list_endpoints(&self) -> Result<Vec<WasapiEndpointInfo>, AudioBackendError> {
        Ok(vec![WasapiEndpointInfo {
            id: "headless-null-sink".to_owned(),
            name: "Headless null audio sink (non-Windows)".to_owned(),
            is_default: true,
            sample_rate_hz: 48_000,
            channels: 2,
        }])
    }
}

/// Windows WASAPI endpoint enumerator backed by `IMMDeviceEnumerator`.
///
/// NOTE: MSVC CI verification required because this Linux build host cannot link `windows` crate
/// COM interfaces locally.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WasapiBackend;

#[cfg(windows)]
impl AudioBackend for WasapiBackend {
    fn name(&self) -> &'static str {
        "wasapi"
    }

    fn list_endpoints(&self) -> Result<Vec<WasapiEndpointInfo>, AudioBackendError> {
        use windows::Win32::Media::Audio::{
            DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
        };
        use windows::Win32::System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        };

        // SAFETY: Initialize COM on this thread for endpoint enumeration; paired with CoUninitialize
        // only when CoInitializeEx succeeded (S_OK or S_FALSE).
        unsafe {
            let init_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let should_uninit = init_hr.is_ok();
            let result = (|| -> Result<Vec<WasapiEndpointInfo>, AudioBackendError> {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| {
                        AudioBackendError::WasapiFailed {
                            context: "CoCreateInstance(MMDeviceEnumerator)".to_owned(),
                            hresult: e.code().0 as u32,
                        }
                    })?;

                let default_id = enumerator
                    .GetDefaultAudioEndpoint(eRender, windows::Win32::Media::Audio::eConsole)
                    .ok()
                    .and_then(|dev| {
                        let pwstr = dev.GetId().ok()?;
                        let s = pwstr.to_string().ok();
                        CoTaskMemFree(Some(pwstr.as_ptr().cast()));
                        s
                    });

                let collection = enumerator
                    .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                    .map_err(|e| AudioBackendError::WasapiFailed {
                        context: "EnumAudioEndpoints".to_owned(),
                        hresult: e.code().0 as u32,
                    })?;
                let count = collection
                    .GetCount()
                    .map_err(|e| AudioBackendError::WasapiFailed {
                        context: "IMMDeviceCollection::GetCount".to_owned(),
                        hresult: e.code().0 as u32,
                    })?;

                if count == 0 {
                    return Err(AudioBackendError::NoOutputDevice);
                }

                let mut endpoints = Vec::with_capacity(count as usize);
                for idx in 0..count {
                    let device =
                        collection
                            .Item(idx)
                            .map_err(|e| AudioBackendError::WasapiFailed {
                                context: "IMMDeviceCollection::Item".to_owned(),
                                hresult: e.code().0 as u32,
                            })?;
                    let pwstr = device
                        .GetId()
                        .map_err(|e| AudioBackendError::WasapiFailed {
                            context: "IMMDevice::GetId".to_owned(),
                            hresult: e.code().0 as u32,
                        })?;
                    let id = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.as_ptr().cast()));
                    let is_default = default_id.as_deref() == Some(id.as_str());
                    endpoints.push(WasapiEndpointInfo {
                        name: if is_default {
                            "Default WASAPI Render Device".to_owned()
                        } else {
                            format!("WASAPI Render Device #{idx}")
                        },
                        id,
                        is_default,
                        sample_rate_hz: 48_000,
                        channels: 2,
                    });
                }
                Ok(endpoints)
            })();

            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_backend_reports_honest_null_sink_and_validates_config() {
        let backend = HeadlessSinkBackend;
        assert_eq!(backend.name(), "headless-sink");
        let Ok(list) = backend.list_endpoints() else {
            panic!("list_endpoints failed");
        };
        assert_eq!(list.len(), 1);
        assert!(list[0].name.contains("non-Windows"));
        assert!(
            backend
                .validate_config(&WasapiOutputConfig::default())
                .is_ok()
        );
        assert!(
            backend
                .validate_config(&WasapiOutputConfig {
                    buffer_frames: 100,
                    ..Default::default()
                })
                .is_err()
        );
    }
}
