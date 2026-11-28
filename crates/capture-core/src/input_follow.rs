//! Notices when the HDMI input changes resolution, so the capture mode can follow it.
//!
//! A source switches resolution through a short blank, and the device's answers can be stale
//! or missing meanwhile, so a new size is only believed when it is read twice in a row.

/// Watches readings of the input resolution for a change that has settled.
#[derive(Debug, Default)]
pub struct InputResolutionFollower {
    /// The size the capture mode was last chosen for.
    followed: Option<(u32, u32)>,
    /// A different size read once, waiting to be read again.
    candidate: Option<(u32, u32)>,
}

impl InputResolutionFollower {
    /// A follower for a capture whose mode was chosen for `followed` (`None` if the input
    /// could not be read then).
    pub fn new(followed: Option<(u32, u32)>) -> Self {
        Self { followed, candidate: None }
    }

    /// Takes the next reading, `None` if the input could not be read. Returns the new size
    /// once, when it differs from the followed one and has been read twice in a row.
    pub fn observe(&mut self, reading: Option<(u32, u32)>) -> Option<(u32, u32)> {
        let changed = reading.filter(|_| reading != self.followed);
        let is_confirmed = changed.is_some() && changed == self.candidate;
        if !is_confirmed {
            self.candidate = changed;
            return None;
        }
        self.candidate = None;
        self.followed = changed;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: Option<(u32, u32)> = Some((1920, 1080));
    const QUAD_HD: Option<(u32, u32)> = Some((2560, 1440));

    #[test]
    fn reports_a_new_size_once_after_two_readings() {
        let mut follower = InputResolutionFollower::new(FULL_HD);
        assert_eq!(follower.observe(QUAD_HD), None);
        assert_eq!(follower.observe(QUAD_HD), QUAD_HD);
        assert_eq!(follower.observe(QUAD_HD), None);
    }

    #[test]
    fn ignores_the_size_it_already_follows() {
        let mut follower = InputResolutionFollower::new(FULL_HD);
        assert_eq!(follower.observe(FULL_HD), None);
        assert_eq!(follower.observe(FULL_HD), None);
    }

    #[test]
    fn a_gap_or_another_size_starts_the_count_again() {
        let mut follower = InputResolutionFollower::new(FULL_HD);
        assert_eq!(follower.observe(QUAD_HD), None);
        assert_eq!(follower.observe(None), None);
        assert_eq!(follower.observe(QUAD_HD), None);
        assert_eq!(follower.observe(FULL_HD), None);
        assert_eq!(follower.observe(QUAD_HD), None);
    }

    #[test]
    fn learns_the_size_when_it_was_unknown_at_the_start() {
        let mut follower = InputResolutionFollower::new(None);
        assert_eq!(follower.observe(FULL_HD), None);
        assert_eq!(follower.observe(FULL_HD), FULL_HD);
    }
}
