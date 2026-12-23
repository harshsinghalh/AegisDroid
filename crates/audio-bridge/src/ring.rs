use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum permitted software volume multiplier (2.0 = +6 dB before soft clipping).
pub const MAX_VOLUME_GAIN: f32 = 2.0;

/// Serialized audio ring telemetry matching TypeScript `AudioRingStats`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioRingStats {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub buffer_frames: usize,
    pub underruns: u64,
    pub overruns: u64,
    pub muted: bool,
    pub volume: f32,
}

/// Errors emitted while constructing a [`PcmRingBuffer`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AudioRingError {
    #[error("sample rate must be non-zero")]
    InvalidSampleRate,
    #[error("channel count must be between 1 and 8 (got {0})")]
    InvalidChannels(u16),
    #[error("buffer frames must be a power of two >= 2 (got {0})")]
    InvalidFrameCapacity(usize),
    #[error("sample buffer capacity overflow for {frames} frames x {channels} channels")]
    CapacityOverflow { frames: usize, channels: u16 },
    #[error("ring endpoints have already been split")]
    AlreadySplit,
}

#[repr(align(64))]
struct CachePaddedAtomicUsize(AtomicUsize);

struct RingInner {
    sample_rate_hz: u32,
    channels: u16,
    frame_capacity: usize,
    sample_capacity: usize,
    /// Power-of-two mask over frames; `head`/`tail` count monotonically in frames.
    frame_mask: usize,
    buffer: Vec<UnsafeCell<f32>>,
    head: CachePaddedAtomicUsize,
    tail: CachePaddedAtomicUsize,
    underruns: AtomicU64,
    overruns: AtomicU64,
    muted: AtomicBool,
    volume_bits: AtomicU32,
    split_taken: AtomicBool,
}

// SAFETY: `head` and `tail` follow single-producer single-consumer Acquire/Release
// ownership so producer and consumer never access the same buffer index concurrently.
// Callers only obtain `SpscProducer` / `SpscConsumer` once via `PcmRingBuffer::split`.
unsafe impl Send for RingInner {}
unsafe impl Sync for RingInner {}

impl RingInner {
    fn current_volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    fn stats(&self) -> AudioRingStats {
        AudioRingStats {
            sample_rate_hz: self.sample_rate_hz,
            channels: self.channels,
            buffer_frames: self.frame_capacity,
            underruns: self.underruns.load(Ordering::Relaxed),
            overruns: self.overruns.load(Ordering::Relaxed),
            muted: self.muted.load(Ordering::Relaxed),
            volume: self.current_volume(),
        }
    }

    fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, MAX_VOLUME_GAIN)
        } else {
            1.0
        };
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    fn available_read_frames(&self) -> usize {
        let head = self.head.0.load(Ordering::Acquire);
        let tail = self.tail.0.load(Ordering::Acquire);
        head.wrapping_sub(tail)
    }

    fn push_f32(&self, interleaved: &[f32]) -> usize {
        let ch = usize::from(self.channels);
        let incoming_frames = interleaved.len() / ch;
        if incoming_frames == 0 {
            return 0;
        }

        let head = self.head.0.load(Ordering::Relaxed);
        let tail = self.tail.0.load(Ordering::Acquire);
        let used = head.wrapping_sub(tail);
        let free = self.frame_capacity.saturating_sub(used);

        let to_write = incoming_frames.min(free);
        if to_write < incoming_frames {
            self.overruns.fetch_add(1, Ordering::Relaxed);
        }

        for f in 0..to_write {
            let slot = head.wrapping_add(f) & self.frame_mask;
            let dst_base = slot * ch;
            let src_base = f * ch;
            for c in 0..ch {
                let sample = interleaved[src_base + c];
                let clean = if sample.is_finite() { sample } else { 0.0 };
                // SAFETY: `to_write <= free`, so this slot is exclusively owned by producer.
                unsafe {
                    *self.buffer[dst_base + c].get() = clean;
                }
            }
        }

        self.head
            .0
            .store(head.wrapping_add(to_write), Ordering::Release);
        to_write
    }

    fn push_i16(&self, interleaved: &[i16]) -> usize {
        let ch = usize::from(self.channels);
        let incoming_frames = interleaved.len() / ch;
        if incoming_frames == 0 {
            return 0;
        }

        let head = self.head.0.load(Ordering::Relaxed);
        let tail = self.tail.0.load(Ordering::Acquire);
        let used = head.wrapping_sub(tail);
        let free = self.frame_capacity.saturating_sub(used);

        let to_write = incoming_frames.min(free);
        if to_write < incoming_frames {
            self.overruns.fetch_add(1, Ordering::Relaxed);
        }

        const INV_I16: f32 = 1.0 / 32768.0;
        for f in 0..to_write {
            let slot = head.wrapping_add(f) & self.frame_mask;
            let dst_base = slot * ch;
            let src_base = f * ch;
            for c in 0..ch {
                let sample = f32::from(interleaved[src_base + c]) * INV_I16;
                // SAFETY: `to_write <= free`, so this slot is exclusively owned by producer.
                unsafe {
                    *self.buffer[dst_base + c].get() = sample;
                }
            }
        }

        self.head
            .0
            .store(head.wrapping_add(to_write), Ordering::Release);
        to_write
    }

    fn pop_f32(&self, out_interleaved: &mut [f32]) -> usize {
        let ch = usize::from(self.channels);
        let requested_frames = out_interleaved.len() / ch;
        if requested_frames == 0 {
            return 0;
        }

        let tail = self.tail.0.load(Ordering::Relaxed);
        let head = self.head.0.load(Ordering::Acquire);
        let available = head.wrapping_sub(tail);

        let to_read = requested_frames.min(available);
        if to_read < requested_frames {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }

        let muted = self.muted.load(Ordering::Relaxed);
        let gain = if muted { 0.0 } else { self.current_volume() };

        for f in 0..to_read {
            let slot = tail.wrapping_add(f) & self.frame_mask;
            let src_base = slot * ch;
            let dst_base = f * ch;
            for c in 0..ch {
                // SAFETY: `to_read <= available`, so this slot is exclusively owned by consumer.
                let raw = unsafe { *self.buffer[src_base + c].get() };
                out_interleaved[dst_base + c] = if muted { 0.0 } else { soft_clip(raw * gain) };
            }
        }

        // Fill remaining requested frames with silence to prevent stale audio replay.
        let filled_samples = to_read * ch;
        let requested_samples = requested_frames * ch;
        out_interleaved[filled_samples..requested_samples].fill(0.0);

        self.tail
            .0
            .store(tail.wrapping_add(to_read), Ordering::Release);
        to_read
    }

    fn pop_i16(&self, out_interleaved: &mut [i16]) -> usize {
        let ch = usize::from(self.channels);
        let requested_frames = out_interleaved.len() / ch;
        if requested_frames == 0 {
            return 0;
        }

        let tail = self.tail.0.load(Ordering::Relaxed);
        let head = self.head.0.load(Ordering::Acquire);
        let available = head.wrapping_sub(tail);

        let to_read = requested_frames.min(available);
        if to_read < requested_frames {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }

        let muted = self.muted.load(Ordering::Relaxed);
        let gain = if muted { 0.0 } else { self.current_volume() };

        for f in 0..to_read {
            let slot = tail.wrapping_add(f) & self.frame_mask;
            let src_base = slot * ch;
            let dst_base = f * ch;
            for c in 0..ch {
                // SAFETY: `to_read <= available`, so this slot is exclusively owned by consumer.
                let raw = unsafe { *self.buffer[src_base + c].get() };
                let shaped = if muted { 0.0 } else { soft_clip(raw * gain) };
                out_interleaved[dst_base + c] = (shaped.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            }
        }

        let filled_samples = to_read * ch;
        let requested_samples = requested_frames * ch;
        out_interleaved[filled_samples..requested_samples].fill(0);

        self.tail
            .0
            .store(tail.wrapping_add(to_read), Ordering::Release);
        to_read
    }
}

/// Smooth soft-clipper preserving linear unity gain inside `[-0.85, 0.85]`
/// and compressing peaks smoothly inside `[-1.0, 1.0]` without hard digital wrap.
#[must_use]
pub fn soft_clip(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    const KNEE: f32 = 0.85;
    let abs = sample.abs();
    if abs <= KNEE {
        return sample;
    }
    let excess = abs - KNEE;
    let headroom = 1.0 - KNEE;
    let compressed = KNEE + headroom * (excess / headroom).tanh();
    compressed.copysign(sample)
}

/// Lock-free single-producer single-consumer PCM ring buffer.
/// Zero heap allocations occur during push or pop operations.
pub struct PcmRingBuffer {
    inner: Arc<RingInner>,
}

impl PcmRingBuffer {
    /// Allocates a new ring buffer. `frame_capacity` must be a power of two >= 2.
    pub fn new(
        sample_rate_hz: u32,
        channels: u16,
        frame_capacity: usize,
    ) -> Result<Self, AudioRingError> {
        if sample_rate_hz == 0 {
            return Err(AudioRingError::InvalidSampleRate);
        }
        if channels == 0 || channels > 8 {
            return Err(AudioRingError::InvalidChannels(channels));
        }
        if frame_capacity < 2 || !frame_capacity.is_power_of_two() {
            return Err(AudioRingError::InvalidFrameCapacity(frame_capacity));
        }
        let sample_capacity = frame_capacity.checked_mul(usize::from(channels)).ok_or(
            AudioRingError::CapacityOverflow {
                frames: frame_capacity,
                channels,
            },
        )?;
        let mut buffer = Vec::with_capacity(sample_capacity);
        buffer.resize_with(sample_capacity, || UnsafeCell::new(0.0));

        Ok(Self {
            inner: Arc::new(RingInner {
                sample_rate_hz,
                channels,
                frame_capacity,
                sample_capacity,
                frame_mask: frame_capacity - 1,
                buffer,
                head: CachePaddedAtomicUsize(AtomicUsize::new(0)),
                tail: CachePaddedAtomicUsize(AtomicUsize::new(0)),
                underruns: AtomicU64::new(0),
                overruns: AtomicU64::new(0),
                muted: AtomicBool::new(false),
                volume_bits: AtomicU32::new(1.0_f32.to_bits()),
                split_taken: AtomicBool::new(false),
            }),
        })
    }

    /// Splits the ring buffer once into statically separated producer and consumer handles.
    pub fn split(&self) -> Result<(SpscProducer, SpscConsumer), AudioRingError> {
        if self.inner.split_taken.swap(true, Ordering::AcqRel) {
            return Err(AudioRingError::AlreadySplit);
        }
        Ok((
            SpscProducer {
                inner: Arc::clone(&self.inner),
            },
            SpscConsumer {
                inner: Arc::clone(&self.inner),
            },
        ))
    }

    #[must_use]
    pub fn sample_capacity(&self) -> usize {
        self.inner.sample_capacity
    }

    #[must_use]
    pub fn available_read_frames(&self) -> usize {
        self.inner.available_read_frames()
    }

    pub fn set_muted(&self, muted: bool) {
        self.inner.set_muted(muted);
    }

    pub fn set_volume(&self, volume: f32) {
        self.inner.set_volume(volume);
    }

    #[must_use]
    pub fn stats(&self) -> AudioRingStats {
        self.inner.stats()
    }
}

/// Exclusive write endpoint for a [`PcmRingBuffer`].
pub struct SpscProducer {
    inner: Arc<RingInner>,
}

impl SpscProducer {
    /// Pushes interleaved `f32` PCM frames without allocating. Returns frames written.
    pub fn push_interleaved_f32(&mut self, interleaved: &[f32]) -> usize {
        self.inner.push_f32(interleaved)
    }

    /// Pushes interleaved `i16` PCM frames (normalized to `f32`) without allocating.
    pub fn push_interleaved_i16(&mut self, interleaved: &[i16]) -> usize {
        self.inner.push_i16(interleaved)
    }

    #[must_use]
    pub fn stats(&self) -> AudioRingStats {
        self.inner.stats()
    }
}

/// Exclusive read endpoint for a [`PcmRingBuffer`].
pub struct SpscConsumer {
    inner: Arc<RingInner>,
}

impl SpscConsumer {
    /// Pops interleaved `f32` PCM frames, applying mute, clamped volume, and soft clipping.
    /// Zero-fills any unfilled tail frames on underrun. Returns frames read from ring.
    pub fn pop_interleaved_f32(&mut self, out_interleaved: &mut [f32]) -> usize {
        self.inner.pop_f32(out_interleaved)
    }

    /// Pops interleaved `i16` PCM frames, applying mute, clamped volume, and soft clipping.
    /// Zero-fills any unfilled tail frames on underrun. Returns frames read from ring.
    pub fn pop_interleaved_i16(&mut self, out_interleaved: &mut [i16]) -> usize {
        self.inner.pop_i16(out_interleaved)
    }

    pub fn set_muted(&self, muted: bool) {
        self.inner.set_muted(muted);
    }

    pub fn set_volume(&self, volume: f32) {
        self.inner.set_volume(volume);
    }

    #[must_use]
    pub fn stats(&self) -> AudioRingStats {
        self.inner.stats()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn validation_rejects_bad_parameters_and_double_split() {
        assert_eq!(
            PcmRingBuffer::new(0, 2, 1024).err(),
            Some(AudioRingError::InvalidSampleRate)
        );
        assert_eq!(
            PcmRingBuffer::new(48_000, 0, 1024).err(),
            Some(AudioRingError::InvalidChannels(0))
        );
        assert_eq!(
            PcmRingBuffer::new(48_000, 2, 1000).err(),
            Some(AudioRingError::InvalidFrameCapacity(1000))
        );

        let Ok(ring) = PcmRingBuffer::new(48_000, 2, 8) else {
            panic!("failed to allocate ring");
        };
        assert!(ring.split().is_ok());
        assert_eq!(ring.split().err(), Some(AudioRingError::AlreadySplit));
    }

    #[test]
    fn overrun_underrun_mute_and_soft_clip_behave_correctly() {
        let Ok(ring) = PcmRingBuffer::new(48_000, 2, 4) else {
            panic!("failed to allocate ring");
        };
        let Ok((mut prod, mut cons)) = ring.split() else {
            panic!("split failed");
        };

        // 5 stereo frames into capacity 4 => 4 written, 1 overrun recorded.
        let src = [0.5_f32; 10];
        assert_eq!(prod.push_interleaved_f32(&src), 4);
        assert_eq!(ring.stats().overruns, 1);

        // Apply +6 dB gain (2.0) and verify soft-clip bounds <= 1.0.
        ring.set_volume(5.0);
        assert_eq!(ring.stats().volume, MAX_VOLUME_GAIN);
        let mut out = [99.0_f32; 12];
        assert_eq!(cons.pop_interleaved_f32(&mut out), 4);
        assert_eq!(ring.stats().underruns, 1);
        for &s in &out[..8] {
            assert!(s > 0.85 && s <= 1.0, "expected soft-clipped peak, got {s}");
        }
        assert_eq!(&out[8..], &[0.0, 0.0, 0.0, 0.0]);

        // Mute zeroes output while still draining frames.
        assert_eq!(prod.push_interleaved_i16(&[16_384, -16_384]), 1);
        ring.set_muted(true);
        let mut i16_out = [123_i16; 2];
        assert_eq!(cons.pop_interleaved_i16(&mut i16_out), 1);
        assert_eq!(i16_out, [0, 0]);
    }

    #[test]
    fn multithreaded_spsc_preserves_sample_order_without_loss() {
        const TOTAL_FRAMES: usize = 50_000;
        const CHUNK: usize = 64;
        let Ok(ring) = PcmRingBuffer::new(48_000, 1, 1024) else {
            panic!("failed to allocate ring");
        };
        let Ok((mut prod, mut cons)) = ring.split() else {
            panic!("split failed");
        };

        let producer = thread::spawn(move || {
            let mut next = 0usize;
            let mut buf = [0.0_f32; CHUNK];
            while next < TOTAL_FRAMES {
                let batch = (TOTAL_FRAMES - next).min(CHUNK);
                for (i, slot) in buf[..batch].iter_mut().enumerate() {
                    // Use exact representable f32 sequence values normalized within knee.
                    *slot = ((next + i) % 1000) as f32 * 0.0005;
                }
                let mut offset = 0usize;
                while offset < batch {
                    let written = prod.push_interleaved_f32(&buf[offset..batch]);
                    if written == 0 {
                        thread::yield_now();
                    } else {
                        offset += written;
                    }
                }
                next += batch;
            }
        });

        let mut received = 0usize;
        let mut buf = [0.0_f32; CHUNK];
        while received < TOTAL_FRAMES {
            let need = (TOTAL_FRAMES - received).min(CHUNK);
            let got = cons.pop_interleaved_f32(&mut buf[..need]);
            if got == 0 {
                thread::yield_now();
                continue;
            }
            for (i, &sample) in buf[..got].iter().enumerate() {
                let expected = ((received + i) % 1000) as f32 * 0.0005;
                assert!(
                    (sample - expected).abs() < 1e-6,
                    "sample mismatch at {}: {} != {}",
                    received + i,
                    sample,
                    expected
                );
            }
            received += got;
        }

        assert!(producer.join().is_ok());
        assert_eq!(received, TOTAL_FRAMES);
    }
}
