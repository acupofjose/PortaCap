//! A one-slot "latest frame wins" hand-off between the capture thread and the UI.
//!
//! The capture callback runs on its own dispatch queue. If the UI has not
//! drawn the previous frame yet, the old one is thrown away rather than
//! queued: a queue would add a frame of latency every time the UI falls
//! behind, and for games fresh beats complete.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Shared single-slot mailbox. Cloning gives another handle to the same slot.
#[derive(Debug)]
pub struct FrameMailbox<Frame> {
    shared: Arc<Shared<Frame>>,
}

#[derive(Debug)]
struct Shared<Frame> {
    slot: Mutex<Option<Frame>>,
    delivered_count: AtomicU64,
    replaced_count: AtomicU64,
}

impl<Frame> Clone for FrameMailbox<Frame> {
    fn clone(&self) -> Self {
        Self { shared: Arc::clone(&self.shared) }
    }
}

impl<Frame> Default for FrameMailbox<Frame> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Frame> FrameMailbox<Frame> {
    /// Creates an empty mailbox.
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                slot: Mutex::new(None),
                delivered_count: AtomicU64::new(0),
                replaced_count: AtomicU64::new(0),
            }),
        }
    }

    /// Stores `frame`, replacing any frame the UI has not taken yet.
    /// Returns `true` if the slot was empty, which means the UI needs a wake-up.
    /// If it was full, a wake-up is already pending.
    pub fn put(&self, frame: Frame) -> bool {
        let mut slot = self.shared.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let was_empty = slot.is_none();
        if !was_empty {
            self.shared.replaced_count.fetch_add(1, Ordering::Relaxed);
        }
        *slot = Some(frame);
        was_empty
    }

    /// Takes the newest frame, if any, leaving the slot empty.
    pub fn take(&self) -> Option<Frame> {
        let frame = self.shared.slot.lock().unwrap_or_else(PoisonError::into_inner).take();
        if frame.is_some() {
            self.shared.delivered_count.fetch_add(1, Ordering::Relaxed);
        }
        frame
    }

    /// Frames the UI has taken so far.
    pub fn delivered_count(&self) -> u64 {
        self.shared.delivered_count.load(Ordering::Relaxed)
    }

    /// Frames thrown away because a newer one arrived before the UI drew.
    pub fn replaced_count(&self) -> u64 {
        self.shared.replaced_count.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_frame_wins() {
        let mailbox = FrameMailbox::new();
        assert!(mailbox.put(1), "first put needs a wake-up");
        assert!(!mailbox.put(2), "second put piggybacks on the pending wake-up");
        assert_eq!(mailbox.take(), Some(2));
        assert_eq!(mailbox.take(), None);
        assert_eq!(mailbox.replaced_count(), 1);
        assert_eq!(mailbox.delivered_count(), 1);
    }

    #[test]
    fn works_across_threads() {
        let mailbox = FrameMailbox::new();
        let producer = mailbox.clone();
        let handle = std::thread::spawn(move || {
            for frame in 0..1000 {
                producer.put(frame);
            }
        });
        handle.join().expect("producer thread");
        assert_eq!(mailbox.take(), Some(999));
    }
}
