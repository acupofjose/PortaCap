//! The fake device's timing loop, shared by every platform's fake backend.
//!
//! It decides *when* a frame is due and *which* picture it shows (repeats for the 30-in-60
//! scenario, silence after an unplug). The caller draws and delivers the frame, because the
//! image type is platform-specific (a `CVPixelBuffer` on macOS, plain bytes elsewhere).

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::{FrameSchedule, Scenario};

/// Delivery jitter, to keep the stats overlay honest.
const FAKE_JITTER: Duration = Duration::from_micros(400);

/// What the loop asks the caller to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameTick {
    /// Draw and deliver this picture now. Equal numbers on neighbouring ticks mean the
    /// scenario repeats a picture.
    Picture(u64),
    /// The scenario "unplugs" the device now; no more frames will be asked for.
    Unplugged,
}

/// Runs until `stop_receiver` gets a message (or its sender is dropped), calling `on_tick`
/// at `fps` frames per second. `on_tick` returns `false` to end the loop early, for example
/// when it cannot create a frame.
pub fn run_frame_loop(
    scenario: Scenario,
    fps: f64,
    stop_receiver: &mpsc::Receiver<()>,
    mut on_tick: impl FnMut(FrameTick) -> bool,
) {
    let mut schedule = FrameSchedule::new(fps, FAKE_JITTER);
    let started = Instant::now();
    let disappear_after = scenario.disappears_after_seconds().map(Duration::from_secs);
    let mut next_due = Instant::now();
    for frame_index in 0_u64.. {
        // Pace against an absolute deadline so the time spent drawing a frame and the
        // sleep overshoot do not add to the interval and drag the rate below target.
        next_due += schedule.next_delay();
        let now = Instant::now();
        if now.saturating_duration_since(next_due) > schedule.frame_interval() {
            // Drawing is slower than the target rate: skip the backlog, no catch-up burst.
            next_due = now;
        }
        // Not `recv_timeout`: on Windows a timed channel wait ends only on a step of the system
        // timer (about 15.6 ms), so 60 fps came out in bursts and gaps. `sleep` uses a
        // high-resolution timer there. Measured 2026-11-28.
        thread::sleep(next_due.saturating_duration_since(now));
        if stop_receiver.try_recv() != Err(mpsc::TryRecvError::Empty) {
            return;
        }
        if disappear_after.is_some_and(|limit| started.elapsed() > limit) {
            on_tick(FrameTick::Unplugged);
            // Stay alive but silent, like a stick whose USB link dropped.
            let _ = stop_receiver.recv();
            return;
        }
        if !on_tick(FrameTick::Picture(frame_index / scenario.repeat_count())) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_repeat_as_the_scenario_says_and_stop_ends_the_loop() {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let mut seen = Vec::new();
        run_frame_loop(Scenario::ThirtyInSixty, 1000.0, &stop_receiver, |tick| {
            seen.push(tick);
            if seen.len() == 4 {
                let _ = stop_sender.send(());
            }
            true
        });
        let expected = [0, 0, 1, 1].map(FrameTick::Picture);
        assert_eq!(seen, expected);
    }

    #[test]
    fn returning_false_ends_the_loop() {
        let (_stop_sender, stop_receiver) = mpsc::channel();
        let mut ticks = 0;
        run_frame_loop(Scenario::Normal, 1000.0, &stop_receiver, |_| {
            ticks += 1;
            false
        });
        assert_eq!(ticks, 1);
    }
}
