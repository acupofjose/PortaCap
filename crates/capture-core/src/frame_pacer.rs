//! Decides, one screen refresh at a time, whether to show an in-between picture or the newest
//! real one (frame generation, D-020).
//!
//! An in-between picture needs the real picture after it, so when a new picture arrives the
//! screen first shows the one halfway between it and the one before, and the real one half a
//! source period later. That delay is the price of smoother motion. A picture that takes time
//! to make delays both: the earlier real picture stays up until it is ready, for at most half a
//! source period, after which the newest picture is shown without it. A real picture that the
//! next one overtakes still gets one refresh, so that none is skipped. The pacer stays out of
//! the way (always the newest picture) unless the source is steady and the screen can show
//! twice as many pictures as the source sends.
//!
//! Times are plain microsecond counts, like [`crate::cadence`], so tests can make them up.

use std::collections::VecDeque;

/// New-picture intervals the source period is estimated from.
const SOURCE_INTERVALS_KEPT: usize = 8;
/// Refresh intervals the screen period is estimated from.
const REFRESH_INTERVALS_KEPT: usize = 32;
/// Intervals needed before either estimate is trusted.
const MINIMUM_INTERVALS: usize = 4;
/// A longer gap between refreshes means drawing had stopped, so it says nothing about the screen.
const LONGEST_REFRESH_INTERVAL_MICROS: u64 = 50_000;
/// Below 20 new pictures a second the added delay (over 25 ms) is not worth it.
const LONGEST_SOURCE_PERIOD_MICROS: u64 = 50_000;

/// What to draw on one refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacedPicture {
    /// The newest real picture.
    Newest,
    /// The picture halfway between the one before the newest and the newest.
    Between,
    /// The one before the newest: still up while the in-between picture is being made, or
    /// getting the refresh the newest picture's arrival took from it.
    Earlier,
}

/// Whether in-between pictures are being shown, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacingState {
    /// Not enough pictures or refreshes seen yet.
    Measuring,
    /// In-between pictures are shown.
    Active {
        /// Time between two new pictures from the source.
        source_period_micros: u64,
    },
    /// New pictures arrive at irregular times, for example on a still menu.
    UnsteadySource,
    /// Fewer than 20 new pictures a second.
    SourceTooSlow,
    /// The screen refreshes less than about twice per new picture.
    ScreenTooSlow,
}

/// Counts that show how well the pacing holds up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PacingCounts {
    /// In-between pictures shown.
    pub shown: u64,
    /// In-between pictures not shown because they were not ready in time.
    pub late: u64,
    /// Real pictures that the next one overtook before their turn, and that were therefore
    /// shown a refresh late.
    pub delayed: u64,
}

/// The newest pair of pictures, and how far showing it has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Pair {
    /// Nothing between to show.
    #[default]
    Done,
    /// The in-between picture is due once it is ready. The newest picture arrived at this time.
    /// The one before it may still be owed a refresh, having not been shown by itself.
    Waiting { arrived_micros: u64, is_earlier_owed: bool },
    /// The in-between picture has been on screen since this time.
    Showing { since_micros: u64 },
}

/// Times in-between pictures against the screen's refreshes.
#[derive(Debug, Default)]
pub struct FramePacer {
    source_intervals_micros: VecDeque<u64>,
    refresh_intervals_micros: VecDeque<u64>,
    last_picture_micros: Option<u64>,
    last_refresh_micros: Option<u64>,
    pair: Pair,
    counts: PacingCounts,
}

impl FramePacer {
    /// Creates a pacer that has seen nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that a picture differing from the one before arrived at `arrival_micros`. Do
    /// not call it for repeats of a picture.
    pub fn new_picture(&mut self, arrival_micros: u64) {
        let interval = self.last_picture_micros.map(|last| arrival_micros.saturating_sub(last));
        self.last_picture_micros = Some(arrival_micros);
        let Some(interval) = interval else { return };
        push_bounded(&mut self.source_intervals_micros, interval, SOURCE_INTERVALS_KEPT);
        let is_earlier_owed = matches!(self.pair, Pair::Showing { .. });
        match self.pair {
            Pair::Done => {}
            Pair::Waiting { .. } => self.counts.late += 1,
            Pair::Showing { .. } => self.counts.delayed += 1,
        }
        // After a pause the two pictures are far apart in time: nothing sensible lies between.
        let is_close_enough = matches!(
            self.state(),
            PacingState::Active { source_period_micros }
                if interval <= source_period_micros * 3 / 2
        );
        self.pair = if is_close_enough {
            Pair::Waiting { arrived_micros: arrival_micros, is_earlier_owed }
        } else {
            Pair::Done
        };
    }

    /// Says what the refresh being drawn at `now_micros` should show. `is_between_ready` says
    /// whether the in-between picture of the newest pair can be drawn yet.
    pub fn refresh(&mut self, now_micros: u64, is_between_ready: bool) -> PacedPicture {
        self.record_refresh(now_micros);
        let PacingState::Active { source_period_micros } = self.state() else {
            self.pair = Pair::Done;
            return PacedPicture::Newest;
        };
        let half_period = source_period_micros / 2;
        match self.pair {
            Pair::Done => PacedPicture::Newest,
            Pair::Waiting { arrived_micros, is_earlier_owed: true } => {
                self.pair = Pair::Waiting { arrived_micros, is_earlier_owed: false };
                PacedPicture::Earlier
            }
            Pair::Waiting { arrived_micros, .. } => {
                self.start_between(now_micros, arrived_micros + half_period, is_between_ready)
            }
            Pair::Showing { since_micros } => {
                // Half a refresh of slack: refreshes jitter, and the real picture belongs on
                // the refresh nearest to half a source period after the in-between one.
                let slack = median(&self.refresh_intervals_micros).unwrap_or(0) / 2;
                if now_micros.saturating_sub(since_micros) + slack < half_period {
                    return PacedPicture::Between;
                }
                self.pair = Pair::Done;
                PacedPicture::Newest
            }
        }
    }

    /// Shows the in-between picture if it is ready, keeps the earlier one up while there is
    /// still time before `deadline_micros`, and gives up after that.
    fn start_between(
        &mut self,
        now_micros: u64,
        deadline_micros: u64,
        is_between_ready: bool,
    ) -> PacedPicture {
        if is_between_ready {
            self.counts.shown += 1;
            self.pair = Pair::Showing { since_micros: now_micros };
            return PacedPicture::Between;
        }
        if now_micros < deadline_micros {
            return PacedPicture::Earlier;
        }
        self.counts.late += 1;
        self.pair = Pair::Done;
        PacedPicture::Newest
    }

    /// Whether in-between pictures are being shown, and if not, why.
    pub fn state(&self) -> PacingState {
        if self.source_intervals_micros.len() < MINIMUM_INTERVALS {
            return PacingState::Measuring;
        }
        let Some(period) = median(&self.source_intervals_micros) else {
            return PacingState::Measuring;
        };
        if period > LONGEST_SOURCE_PERIOD_MICROS {
            return PacingState::SourceTooSlow;
        }
        if !is_steady(&self.source_intervals_micros, period) {
            return PacingState::UnsteadySource;
        }
        if self.refresh_intervals_micros.len() < MINIMUM_INTERVALS {
            return PacingState::Measuring;
        }
        let refresh = median(&self.refresh_intervals_micros).unwrap_or(u64::MAX);
        // Each new picture needs two refreshes. Ten percent spare covers 59.94 against 60.
        if refresh.saturating_mul(20) > period.saturating_mul(11) {
            return PacingState::ScreenTooSlow;
        }
        PacingState::Active { source_period_micros: period }
    }

    /// Counts since the pacer was created.
    pub fn counts(&self) -> PacingCounts {
        self.counts
    }

    fn record_refresh(&mut self, now_micros: u64) {
        let interval = self.last_refresh_micros.map(|last| now_micros.saturating_sub(last));
        self.last_refresh_micros = Some(now_micros);
        if let Some(interval) = interval
            && interval <= LONGEST_REFRESH_INTERVAL_MICROS
        {
            push_bounded(&mut self.refresh_intervals_micros, interval, REFRESH_INTERVALS_KEPT);
        }
    }
}

fn push_bounded(values: &mut VecDeque<u64>, value: u64, limit: usize) {
    if values.len() == limit {
        values.pop_front();
    }
    values.push_back(value);
}

/// The middle value, or `None` for no values. Sorts a copy of at most a few dozen numbers.
fn median(values: &VecDeque<u64>) -> Option<u64> {
    let mut sorted: Vec<u64> = values.iter().copied().collect();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied()
}

/// True when at least three intervals in four are within a quarter of `period`.
fn is_steady(intervals: &VecDeque<u64>, period: u64) -> bool {
    let near = intervals.iter().filter(|&&interval| interval.abs_diff(period) <= period / 4);
    near.count() * 4 >= intervals.len() * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE_60_FPS: u64 = 16_667;
    const SOURCE_30_FPS: u64 = 33_333;
    const SCREEN_60_HZ: u64 = 16_667;
    const SCREEN_120_HZ: u64 = 8_333;
    const SCREEN_144_HZ: u64 = 6_946;

    /// Runs a steady source against a steady screen and returns what each refresh showed,
    /// with its time. Pictures arrive a little after a refresh, as they would by chance.
    fn run(
        pacer: &mut FramePacer,
        source: u64,
        screen: u64,
        until: u64,
    ) -> Vec<(u64, PacedPicture)> {
        run_with_maker(pacer, source, screen, until, 0)
    }

    /// Like [`run`], with in-between pictures that are ready `making_micros` after the newest
    /// picture arrives.
    fn run_with_maker(
        pacer: &mut FramePacer,
        source: u64,
        screen: u64,
        until: u64,
        making_micros: u64,
    ) -> Vec<(u64, PacedPicture)> {
        let mut shown = Vec::new();
        let mut next_picture = 1_000;
        let mut arrived = 0;
        let mut now = 0;
        while now < until {
            while next_picture <= now {
                pacer.new_picture(next_picture);
                arrived = next_picture;
                next_picture += source;
            }
            shown.push((now, pacer.refresh(now, now >= arrived + making_micros)));
            now += screen;
        }
        shown
    }

    /// Lengths of the runs of equal choices in the last second, once everything has settled.
    fn settled_runs(shown: &[(u64, PacedPicture)]) -> Vec<(PacedPicture, usize)> {
        let start = shown.last().map_or(0, |(time, _)| time.saturating_sub(1_000_000));
        let mut runs: Vec<(PacedPicture, usize)> = Vec::new();
        for (_, picture) in shown.iter().filter(|(time, _)| *time >= start) {
            match runs.last_mut() {
                Some((last, count)) if last == picture => *count += 1,
                _ => runs.push((*picture, 1)),
            }
        }
        // The first and last runs may be cut off by the window.
        runs[1..runs.len() - 1].to_vec()
    }

    #[test]
    fn sixty_on_a_120_hz_screen_alternates() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_60_FPS, SCREEN_120_HZ, 2_000_000);
        assert!(settled_runs(&shown).iter().all(|&(_, length)| length == 1), "{pacer:?}");
        assert_eq!(pacer.counts().delayed, 0);
        assert!(pacer.counts().shown > 90);
    }

    #[test]
    fn thirty_on_a_120_hz_screen_holds_each_picture_for_two_refreshes() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_30_FPS, SCREEN_120_HZ, 2_000_000);
        assert!(settled_runs(&shown).iter().all(|&(_, length)| length == 2), "{pacer:?}");
    }

    #[test]
    fn thirty_on_a_60_hz_screen_alternates() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_30_FPS, SCREEN_60_HZ, 2_000_000);
        assert!(settled_runs(&shown).iter().all(|&(_, length)| length == 1), "{pacer:?}");
    }

    #[test]
    fn sixty_on_a_144_hz_screen_shows_every_picture_both_ways() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_60_FPS, SCREEN_144_HZ, 2_000_000);
        let runs = settled_runs(&shown);
        let between: Vec<usize> = runs
            .iter()
            .filter(|(picture, _)| *picture == PacedPicture::Between)
            .map(|&(_, length)| length)
            .collect();
        assert!(between.iter().all(|&length| length == 1), "{runs:?}");
        assert!(between.len() >= 55, "{runs:?}");
        assert_eq!(pacer.counts().delayed, 0);
    }

    #[test]
    fn the_real_picture_follows_half_a_source_period_later() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_30_FPS, SCREEN_120_HZ, 2_000_000);
        let mut between_since = None;
        let mut holds = Vec::new();
        for (time, picture) in shown {
            match (picture, between_since) {
                (PacedPicture::Between, None) => between_since = Some(time),
                (PacedPicture::Newest, Some(start)) => {
                    holds.push(time - start);
                    between_since = None;
                }
                _ => {}
            }
        }
        assert!(holds.len() > 40, "{holds:?}");
        assert!(
            holds.iter().all(|hold| hold.abs_diff(SOURCE_30_FPS / 2) < SCREEN_120_HZ / 2),
            "{holds:?}"
        );
    }

    #[test]
    fn a_screen_without_room_for_both_pictures_shows_only_real_ones() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, SOURCE_60_FPS, SCREEN_60_HZ, 2_000_000);
        assert!(shown.iter().all(|(_, picture)| *picture == PacedPicture::Newest));
        assert_eq!(pacer.state(), PacingState::ScreenTooSlow);
    }

    #[test]
    fn a_very_slow_source_is_left_alone() {
        let mut pacer = FramePacer::new();
        let shown = run(&mut pacer, 100_000, SCREEN_120_HZ, 2_000_000);
        assert!(shown.iter().all(|(_, picture)| *picture == PacedPicture::Newest));
        assert_eq!(pacer.state(), PacingState::SourceTooSlow);
    }

    #[test]
    fn irregular_pictures_are_left_alone() {
        let mut pacer = FramePacer::new();
        let mut time = 0;
        for gap in [16_000, 48_000, 17_000, 33_000, 16_000, 50_000, 20_000, 40_000, 9_000] {
            time += gap;
            pacer.new_picture(time);
        }
        assert_eq!(pacer.state(), PacingState::UnsteadySource);
        assert_eq!(pacer.refresh(time + 1_000, true), PacedPicture::Newest);
    }

    #[test]
    fn the_first_picture_after_a_pause_is_shown_at_once() {
        let mut pacer = FramePacer::new();
        run(&mut pacer, SOURCE_60_FPS, SCREEN_120_HZ, 1_000_000);
        pacer.new_picture(1_400_000);
        assert_eq!(pacer.refresh(1_400_100, true), PacedPicture::Newest);
    }

    #[test]
    fn the_earlier_picture_stays_up_while_the_between_one_is_made() {
        let mut pacer = FramePacer::new();
        let shown = run_with_maker(&mut pacer, SOURCE_30_FPS, SCREEN_120_HZ, 2_000_000, 10_000);
        let order: Vec<PacedPicture> =
            settled_runs(&shown).iter().map(|&(picture, _)| picture).collect();
        let cycle = [PacedPicture::Earlier, PacedPicture::Between, PacedPicture::Newest];
        assert!(order.windows(3).any(|three| three == cycle), "{order:?}");
        assert_eq!((pacer.counts().late, pacer.counts().delayed), (0, 0), "{pacer:?}");
        assert!(pacer.counts().shown > 40, "{pacer:?}");
    }

    #[test]
    fn a_delayed_real_picture_still_gets_a_refresh() {
        let mut pacer = FramePacer::new();
        run(&mut pacer, SOURCE_60_FPS, SCREEN_120_HZ, 1_000_000);
        // The next two pictures, the second overtaking the first one's real picture.
        let first = 1_001_000;
        pacer.new_picture(first);
        assert_eq!(pacer.refresh(first + 7_000, true), PacedPicture::Between);
        pacer.new_picture(first + SOURCE_60_FPS);
        let after = first + SOURCE_60_FPS + 1_000;
        assert_eq!(pacer.refresh(after, true), PacedPicture::Earlier);
        assert_eq!(pacer.refresh(after + SCREEN_120_HZ, true), PacedPicture::Between);
        assert_eq!(pacer.counts().delayed, 1, "{pacer:?}");
    }

    #[test]
    fn a_between_picture_that_takes_too_long_is_skipped() {
        let mut pacer = FramePacer::new();
        let shown = run_with_maker(&mut pacer, SOURCE_30_FPS, SCREEN_120_HZ, 2_000_000, 25_000);
        assert!(shown.iter().all(|(_, picture)| *picture != PacedPicture::Between));
        assert_eq!(pacer.counts().shown, 0);
        assert!(pacer.counts().late > 40, "{pacer:?}");
        // The newest picture still gets its turn before the next one arrives.
        assert!(settled_runs(&shown).iter().any(|&(picture, _)| picture == PacedPicture::Newest));
    }

    #[test]
    fn it_starts_by_measuring() {
        let mut pacer = FramePacer::new();
        assert_eq!(pacer.state(), PacingState::Measuring);
        assert_eq!(pacer.refresh(0, true), PacedPicture::Newest);
    }
}
