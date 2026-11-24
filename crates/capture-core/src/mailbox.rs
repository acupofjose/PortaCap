//! A one-slot "latest frame wins" hand-off between the capture thread and the UI.
//!
//! The capture callback runs on its own dispatch queue. If the UI has not
//! drawn the previous frame yet, the old one is thrown away rather than
//! queued: a queue would add a frame of latency every time the UI falls
//! behind, and for games fresh beats complete.
//!
//! Not every thrown-away frame matters. A stick capturing at 120 fps sends each picture of a
//! 60 fps game twice, and its clock drifts against the display's, so now and then two frames
//! land between display refreshes and one is dropped; usually it is a copy of a picture that
//! is shown anyway. The mailbox therefore also counts **lost pictures**: dropped frames whose
//! picture (by fingerprint, see [`crate::luma_plane`]) was neither on screen nor in the frame
//! that replaced it, so it was never seen.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Shared single-slot mailbox. Cloning gives another handle to the same slot.
#[derive(Debug)]
pub struct FrameMailbox<Frame> {
    shared: Arc<Shared<Frame>>,
}

#[derive(Debug)]
struct Shared<Frame> {
    slot: Mutex<Slot<Frame>>,
    delivered_count: AtomicU64,
    replaced_count: AtomicU64,
    lost_picture_count: AtomicU64,
}

/// What the lock protects: the waiting frame with its picture fingerprint, and the
/// fingerprint of the last frame the UI took.
#[derive(Debug)]
struct Slot<Frame> {
    waiting: Option<(Frame, u64)>,
    last_taken_picture: Option<u64>,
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
                slot: Mutex::new(Slot { waiting: None, last_taken_picture: None }),
                delivered_count: AtomicU64::new(0),
                replaced_count: AtomicU64::new(0),
                lost_picture_count: AtomicU64::new(0),
            }),
        }
    }

    /// Stores `frame`, replacing any frame the UI has not taken yet. `picture` is the frame's
    /// content fingerprint; equal fingerprints mean the same picture.
    /// Returns `true` if the slot was empty, which means the UI needs a wake-up.
    /// If it was full, a wake-up is already pending.
    pub fn put(&self, frame: Frame, picture: u64) -> bool {
        let mut slot = self.shared.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = slot.waiting.replace((frame, picture));
        let Some((_, replaced_picture)) = replaced else { return true };
        self.shared.replaced_count.fetch_add(1, Ordering::Relaxed);
        let is_shown_anyway =
            replaced_picture == picture || slot.last_taken_picture == Some(replaced_picture);
        if !is_shown_anyway {
            self.shared.lost_picture_count.fetch_add(1, Ordering::Relaxed);
        }
        false
    }

    /// Takes the newest frame, if any, leaving the slot empty.
    pub fn take(&self) -> Option<Frame> {
        let mut slot = self.shared.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let (frame, picture) = slot.waiting.take()?;
        slot.last_taken_picture = Some(picture);
        self.shared.delivered_count.fetch_add(1, Ordering::Relaxed);
        Some(frame)
    }

    /// Frames the UI has taken so far.
    pub fn delivered_count(&self) -> u64 {
        self.shared.delivered_count.load(Ordering::Relaxed)
    }

    /// Frames thrown away because a newer one arrived before the UI drew.
    pub fn replaced_count(&self) -> u64 {
        self.shared.replaced_count.load(Ordering::Relaxed)
    }

    /// Thrown-away frames whose picture was never on screen: not the picture shown before,
    /// and not the picture of the frame that replaced it. This is what the user can miss.
    pub fn lost_picture_count(&self) -> u64 {
        self.shared.lost_picture_count.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_frame_wins() {
        let mailbox = FrameMailbox::new();
        assert!(mailbox.put(1, 1), "first put needs a wake-up");
        assert!(!mailbox.put(2, 2), "second put piggybacks on the pending wake-up");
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
                producer.put(frame, frame);
            }
        });
        handle.join().expect("producer thread");
        assert_eq!(mailbox.take(), Some(999));
    }

    #[test]
    fn dropping_a_copy_of_the_next_picture_loses_nothing() {
        let mailbox = FrameMailbox::new();
        mailbox.put("A", 1);
        mailbox.put("A again", 1);
        assert_eq!(mailbox.replaced_count(), 1);
        assert_eq!(mailbox.lost_picture_count(), 0);
    }

    #[test]
    fn dropping_a_copy_of_the_picture_on_screen_loses_nothing() {
        let mailbox = FrameMailbox::new();
        mailbox.put("A", 1);
        assert_eq!(mailbox.take(), Some("A"));
        mailbox.put("A again", 1);
        mailbox.put("B", 2);
        assert_eq!(mailbox.replaced_count(), 1);
        assert_eq!(mailbox.lost_picture_count(), 0);
    }

    #[test]
    fn dropping_a_picture_never_shown_is_counted() {
        let mailbox = FrameMailbox::new();
        mailbox.put("A", 1);
        assert_eq!(mailbox.take(), Some("A"));
        mailbox.put("B", 2);
        mailbox.put("C", 3);
        assert_eq!(mailbox.take(), Some("C"));
        assert_eq!(mailbox.lost_picture_count(), 1, "B was never on screen");
    }
}
