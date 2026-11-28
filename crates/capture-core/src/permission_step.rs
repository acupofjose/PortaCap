//! What the app does about camera permission, so that it asks at most once per launch.

use crate::AccessState;

/// Where the app stands with the camera permission during one launch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PermissionStep {
    /// Nothing has been looked at yet.
    #[default]
    NotChecked,
    /// Ask the system to show its permission question, then check again.
    Ask,
    /// Access is allowed: list the devices and capture.
    UseCamera,
    /// Access is refused or blocked: show how to allow it in the system settings.
    ShowRefused,
    /// The question was asked and the state is still undecided: stop asking and show help.
    ShowUnanswered,
}

impl PermissionStep {
    /// The step that follows this one, now that the system reports `access`.
    ///
    /// Only the first check may ask. Started in a way where macOS cannot show the question
    /// (seen with a bare binary run from another app's shell), the request is answered at
    /// once and the state stays undecided, so asking again would loop without end.
    #[must_use]
    pub fn after(self, access: AccessState) -> Self {
        match access {
            AccessState::Granted => Self::UseCamera,
            AccessState::Denied | AccessState::Restricted => Self::ShowRefused,
            AccessState::NotDetermined if self == Self::NotChecked => Self::Ask,
            AccessState::NotDetermined => Self::ShowUnanswered,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PermissionStep;
    use crate::AccessState;

    fn first_check(access: AccessState) -> PermissionStep {
        PermissionStep::default().after(access)
    }

    #[test]
    fn asks_when_the_first_check_finds_no_decision() {
        assert_eq!(first_check(AccessState::NotDetermined), PermissionStep::Ask);
    }

    #[test]
    fn never_asks_twice_when_the_system_cannot_show_the_question() {
        let mut step = first_check(AccessState::NotDetermined);
        for _ in 0..3 {
            step = step.after(AccessState::NotDetermined);
            assert_eq!(step, PermissionStep::ShowUnanswered);
        }
    }

    #[test]
    fn follows_the_answer_to_the_question() {
        let asked = first_check(AccessState::NotDetermined);
        assert_eq!(asked.after(AccessState::Granted), PermissionStep::UseCamera);
        assert_eq!(asked.after(AccessState::Denied), PermissionStep::ShowRefused);
        assert_eq!(asked.after(AccessState::Restricted), PermissionStep::ShowRefused);
    }

    #[test]
    fn does_not_ask_when_already_decided() {
        assert_eq!(first_check(AccessState::Granted), PermissionStep::UseCamera);
        assert_eq!(first_check(AccessState::Denied), PermissionStep::ShowRefused);
        assert_eq!(first_check(AccessState::Restricted), PermissionStep::ShowRefused);
    }
}
