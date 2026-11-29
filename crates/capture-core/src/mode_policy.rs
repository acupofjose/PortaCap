//! Decides which video mode a session uses, and why, and whether a change of HDMI input calls
//! for a new session (D-009, D-023).
//!
//! [`choose_mode`] ranks modes. This module adds the two facts the player needs around it:
//! the choice source (a saved mode the device offers, or automatic), and the rule that only
//! an automatic choice follows the input. Keeping both here means the player asks one
//! question instead of working out "was this picked by hand?" at every call site.
//!
//! A saved mode the device no longer offers gives an automatic choice. The saved mode itself
//! stays in the settings, so the lock comes back when the device offers that mode again.

use crate::negotiation::find_saved_mode;
use crate::{ModeChoice, NegotiationPreferences, VideoMode, choose_mode};

/// Why a session is in its video mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceSource {
    /// The user's saved mode for this device model, which the device offers.
    Saved,
    /// The mode policy chose it, following the HDMI input when it is known.
    Automatic,
}

/// A video mode and the reason it was chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeDecision {
    /// The mode and frame-rate range to ask the device for.
    pub choice: ModeChoice,
    /// Why this mode.
    pub source: ChoiceSource,
}

/// Decides the video mode for a session of a device offering `modes`.
///
/// `preferences` are the stored ones; `input_resolution` is the HDMI input's size where it is
/// known and takes the place of any input resolution in `preferences`. Returns `None` if the
/// device offers no usable mode.
pub fn decide_mode(
    modes: &[VideoMode],
    preferences: &NegotiationPreferences,
    input_resolution: Option<(u32, u32)>,
) -> Option<ModeDecision> {
    if let Some(saved) = &preferences.saved_mode
        && let Some(choice) = find_saved_mode(modes, saved)
    {
        return Some(ModeDecision { choice, source: ChoiceSource::Saved });
    }
    let automatic =
        NegotiationPreferences { input_resolution, saved_mode: None, ..preferences.clone() };
    let choice = choose_mode(modes, &automatic)?;
    Some(ModeDecision { choice, source: ChoiceSource::Automatic })
}

/// The decision for a new session after the HDMI input settled on `input_resolution`, or
/// `None` if the running session should stay: its mode is saved, or the policy would pick the
/// mode already in use.
pub fn mode_for_new_input(
    modes: &[VideoMode],
    preferences: &NegotiationPreferences,
    current: &ModeDecision,
    input_resolution: (u32, u32),
) -> Option<ModeDecision> {
    if current.source == ChoiceSource::Saved {
        return None;
    }
    let decision = decide_mode(modes, preferences, Some(input_resolution))?;
    (decision.choice != current.choice).then_some(decision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FourCc;
    use crate::SavedMode;
    use crate::video_mode::test_support::mode;

    fn modes() -> Vec<VideoMode> {
        vec![
            mode(0, 1920, 1080, FourCc::YUY2, 60.0),
            mode(1, 1280, 720, FourCc::YUY2, 60.0),
            mode(2, 2560, 1440, FourCc::MJPEG, 30.0),
        ]
    }

    fn saved(width: u32, height: u32) -> NegotiationPreferences {
        NegotiationPreferences {
            saved_mode: Some(SavedMode {
                width,
                height,
                pixel_format: FourCc::YUY2.as_text(),
                fps: 60.0,
            }),
            ..NegotiationPreferences::default()
        }
    }

    fn size(decision: &ModeDecision) -> (u32, u32) {
        (decision.choice.mode.width, decision.choice.mode.height)
    }

    #[test]
    fn an_offered_saved_mode_wins_over_the_input() {
        let decision = decide_mode(&modes(), &saved(1280, 720), Some((1920, 1080))).expect("mode");
        assert_eq!(decision.source, ChoiceSource::Saved);
        assert_eq!(size(&decision), (1280, 720));
    }

    #[test]
    fn a_saved_mode_the_device_does_not_offer_gives_an_automatic_choice() {
        let decision = decide_mode(&modes(), &saved(3840, 2160), Some((1280, 720))).expect("mode");
        assert_eq!(decision.source, ChoiceSource::Automatic);
        assert_eq!(size(&decision), (1280, 720));
    }

    #[test]
    fn without_a_saved_mode_the_choice_is_automatic() {
        let preferences = NegotiationPreferences::default();
        let decision = decide_mode(&modes(), &preferences, None).expect("mode");
        assert_eq!(decision.source, ChoiceSource::Automatic);
        assert_eq!(size(&decision), (1920, 1080));
    }

    #[test]
    fn the_given_input_replaces_a_stored_one() {
        let preferences =
            NegotiationPreferences { input_resolution: Some((1920, 1080)), ..Default::default() };
        let decision = decide_mode(&modes(), &preferences, Some((1280, 720))).expect("mode");
        assert_eq!(size(&decision), (1280, 720));
    }

    #[test]
    fn no_usable_mode_gives_none() {
        assert_eq!(decide_mode(&[], &NegotiationPreferences::default(), None), None);
    }

    #[test]
    fn an_automatic_session_follows_a_new_input() {
        let preferences = NegotiationPreferences::default();
        let current = decide_mode(&modes(), &preferences, Some((1920, 1080))).expect("mode");
        let next = mode_for_new_input(&modes(), &preferences, &current, (1280, 720));
        assert_eq!(next.as_ref().map(size), Some((1280, 720)));
    }

    #[test]
    fn a_saved_session_stays_when_the_input_changes() {
        let preferences = saved(1920, 1080);
        let current = decide_mode(&modes(), &preferences, None).expect("mode");
        assert_eq!(mode_for_new_input(&modes(), &preferences, &current, (1280, 720)), None);
    }

    #[test]
    fn a_session_whose_saved_mode_is_gone_follows_the_input() {
        let preferences = saved(3840, 2160);
        let current = decide_mode(&modes(), &preferences, Some((1920, 1080))).expect("mode");
        let next = mode_for_new_input(&modes(), &preferences, &current, (1280, 720));
        assert_eq!(next.map(|decision| decision.source), Some(ChoiceSource::Automatic));
    }

    #[test]
    fn an_input_that_leads_to_the_same_mode_keeps_the_session() {
        let preferences = NegotiationPreferences::default();
        let current = decide_mode(&modes(), &preferences, Some((1920, 1080))).expect("mode");
        assert_eq!(mode_for_new_input(&modes(), &preferences, &current, (1920, 1080)), None);
    }
}
