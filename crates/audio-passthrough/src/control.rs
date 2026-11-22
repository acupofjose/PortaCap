//! Thread-safe knobs and meters shared between the UI and the audio callbacks.
//!
//! Only atomics, so the real-time output callback never waits on a lock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Audio buffered between input and output, before the user's A/V offset.
/// About one 60 Hz video frame: low enough to feel in sync, high enough to
/// absorb USB and CoreAudio callback jitter.
const BASE_BUFFER_MS: i32 = 15;
/// Never buffer less than this, whatever the offset says, or we underrun.
const MIN_BUFFER_MS: i32 = 5;
/// Largest delay the A/V offset can add.
const MAX_BUFFER_MS: i32 = 250;

/// Live audio numbers for the stats HUD.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioStats {
    /// True while streams are running.
    pub is_running: bool,
    /// Audio waiting in the ring buffer, in milliseconds.
    pub buffered_ms: f64,
    /// Times the output ran dry since start.
    pub underrun_count: u64,
}

/// Shared handle. Clone it freely.
#[derive(Debug, Clone)]
pub struct PassthroughControl {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    volume_bits: AtomicU32,
    is_muted: AtomicBool,
    av_offset_ms: AtomicI32,
    buffered_frames: AtomicUsize,
    input_rate_hz: AtomicU32,
    underrun_count: AtomicU64,
    is_running: AtomicBool,
}

impl PassthroughControl {
    /// Creates controls with a starting volume (0–1), mute state and A/V
    /// offset in milliseconds (positive delays audio).
    pub fn new(volume: f32, is_muted: bool, av_offset_ms: i32) -> Self {
        Self {
            shared: Arc::new(Shared {
                volume_bits: AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()),
                is_muted: AtomicBool::new(is_muted),
                av_offset_ms: AtomicI32::new(av_offset_ms),
                buffered_frames: AtomicUsize::new(0),
                input_rate_hz: AtomicU32::new(48_000),
                underrun_count: AtomicU64::new(0),
                is_running: AtomicBool::new(false),
            }),
        }
    }

    /// Sets the volume (0–1).
    pub fn set_volume(&self, volume: f32) {
        self.shared.volume_bits.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Current volume (0–1).
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed))
    }

    /// Mutes or unmutes. Streams keep running so unmute is instant.
    pub fn set_muted(&self, is_muted: bool) {
        self.shared.is_muted.store(is_muted, Ordering::Relaxed);
    }

    /// True if muted.
    pub fn is_muted(&self) -> bool {
        self.shared.is_muted.load(Ordering::Relaxed)
    }

    /// Sets the A/V offset in milliseconds. Positive delays the audio.
    pub fn set_av_offset_ms(&self, offset_ms: i32) {
        self.shared.av_offset_ms.store(offset_ms, Ordering::Relaxed);
    }

    /// Current A/V offset in milliseconds.
    pub fn av_offset_ms(&self) -> i32 {
        self.shared.av_offset_ms.load(Ordering::Relaxed)
    }

    /// Current numbers for the HUD.
    pub fn stats(&self) -> AudioStats {
        let rate = f64::from(self.shared.input_rate_hz.load(Ordering::Relaxed).max(1));
        let buffered = self.shared.buffered_frames.load(Ordering::Relaxed) as f64;
        AudioStats {
            is_running: self.shared.is_running.load(Ordering::Relaxed),
            buffered_ms: buffered * 1000.0 / rate,
            underrun_count: self.shared.underrun_count.load(Ordering::Relaxed),
        }
    }

    /// Ring-buffer depth to aim for, in input frames.
    pub(crate) fn target_fill_frames(&self) -> usize {
        let buffer_ms = (BASE_BUFFER_MS + self.av_offset_ms()).clamp(MIN_BUFFER_MS, MAX_BUFFER_MS);
        let rate = self.shared.input_rate_hz.load(Ordering::Relaxed);
        (u64::from(rate) * buffer_ms as u64 / 1000) as usize
    }

    pub(crate) fn record_fill(&self, frames: usize) {
        self.shared.buffered_frames.store(frames, Ordering::Relaxed);
    }

    pub(crate) fn record_underrun(&self) {
        self.shared.underrun_count.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn mark_running(&self, input_rate_hz: u32, is_running: bool) {
        self.shared.input_rate_hz.store(input_rate_hz, Ordering::Relaxed);
        self.shared.is_running.store(is_running, Ordering::Relaxed);
        if is_running {
            self.shared.underrun_count.store(0, Ordering::Relaxed);
        }
    }
}
