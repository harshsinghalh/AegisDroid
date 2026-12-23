//! Low-latency lock-free SPSC audio ring buffer and platform audio backend adapter
//! bridging guest `virtio-snd` PCM streams with host WASAPI on Windows.

pub mod backend;
pub mod ring;

#[cfg(windows)]
pub use backend::WasapiBackend;
pub use backend::{
    AudioBackend, AudioBackendError, HeadlessSinkBackend, WasapiEndpointInfo, WasapiOutputConfig,
};
pub use ring::{
    AudioRingError, AudioRingStats, PcmRingBuffer, SpscConsumer, SpscProducer, soft_clip,
};
