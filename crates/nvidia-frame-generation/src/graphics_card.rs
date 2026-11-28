//! Which graphics cards the computer has, and whether NVIDIA's frame generation suits them
//! (D-020).
//!
//! NVIDIA supports the effect on its Ada (RTX 40) and Blackwell (RTX 50) cards:
//! <https://docs.nvidia.com/maxine/vfx/latest/Filters/VideoFrameGeneration.html>. A card's
//! generation is read from its PCI device number, which NVIDIA hands out in blocks per chip
//! (<https://pci-ids.ucw.cz/read/PC/10de>).

use std::fmt;

/// NVIDIA's PCI vendor number.
const NVIDIA_VENDOR_ID: u32 = 0x10DE;
/// The first device number of the Ada chips. Everything below is an older generation.
const FIRST_ADA_DEVICE_ID: u32 = 0x2600;
/// The last device number of the Blackwell chips. Cards above it are newer than this list.
const LAST_BLACKWELL_DEVICE_ID: u32 = 0x2FFF;

/// The oldest driver NVIDIA names for its Video Effects runtime on 64-bit Windows.
/// <https://docs.nvidia.com/maxine/vfx/latest/WindowsVFXSDK/GetStartedonWindows.html>
pub const OLDEST_DRIVER: DriverVersion = DriverVersion { major: 570, minor: 65 };

/// An NVIDIA driver version as NVIDIA writes it, for instance 621.01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DriverVersion {
    /// The part before the point.
    pub major: u32,
    /// The two digits after the point.
    pub minor: u32,
}

impl DriverVersion {
    /// Reads NVIDIA's version out of the four-part version Windows keeps for the driver:
    /// 32.0.16.2101 is NVIDIA 621.01, the last digit of the third part followed by the
    /// fourth.
    pub fn from_windows_version(version: u64) -> Self {
        let third = (version >> 16) & 0xFFFF;
        let fourth = version & 0xFFFF;
        let joined = u32::try_from((third % 10) * 10_000 + fourth).unwrap_or(u32::MAX);
        Self { major: joined / 100, minor: joined % 100 }
    }
}

impl fmt::Display for DriverVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{:02}", self.major, self.minor)
    }
}

/// A graphics card as the system describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsCard {
    /// Its name, for instance "NVIDIA GeForce RTX 5070".
    pub name: String,
    /// PCI vendor number.
    pub vendor_id: u32,
    /// PCI device number.
    pub device_id: u32,
    /// The system's four-part driver version packed into one number, if it gave one.
    pub windows_driver_version: Option<u64>,
}

/// What to tell the user about NVIDIA's runtime on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardAdvice {
    /// A supported card with a new enough driver: the download is suggested.
    Suggested {
        /// The card's name.
        card: String,
    },
    /// A supported card whose driver is too old for the runtime.
    DriverTooOld {
        /// The card's name.
        card: String,
        /// The driver installed now.
        installed: DriverVersion,
    },
    /// An NVIDIA card newer than the ones known here. It may well work.
    Untried {
        /// The card's name.
        card: String,
    },
    /// An NVIDIA card of a generation without frame generation.
    CardTooOld {
        /// The card's name.
        card: String,
    },
    /// No NVIDIA card at all.
    NoNvidiaCard,
}

impl CardAdvice {
    /// Whether the runtime is worth downloading on this computer.
    pub fn allows_download(&self) -> bool {
        !matches!(self, Self::CardTooOld { .. } | Self::NoNvidiaCard)
    }
}

/// How well a card suits the effect; later variants are better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Generation {
    Older,
    Newer,
    Supported,
}

fn generation(card: &GraphicsCard) -> Generation {
    match card.device_id {
        id if id < FIRST_ADA_DEVICE_ID => Generation::Older,
        id if id > LAST_BLACKWELL_DEVICE_ID => Generation::Newer,
        _ => Generation::Supported,
    }
}

/// Advice for a computer with these cards, going by its best NVIDIA card.
pub fn card_advice(cards: &[GraphicsCard]) -> CardAdvice {
    let nvidia_cards = cards.iter().filter(|card| card.vendor_id == NVIDIA_VENDOR_ID);
    let Some(best) = nvidia_cards.max_by_key(|card| generation(card)) else {
        return CardAdvice::NoNvidiaCard;
    };
    let card = best.name.clone();
    let old_driver = best
        .windows_driver_version
        .map(DriverVersion::from_windows_version)
        .filter(|installed| *installed < OLDEST_DRIVER);
    match (generation(best), old_driver) {
        (Generation::Older, _) => CardAdvice::CardTooOld { card },
        (_, Some(installed)) => CardAdvice::DriverTooOld { card, installed },
        (Generation::Newer, None) => CardAdvice::Untried { card },
        (Generation::Supported, None) => CardAdvice::Suggested { card },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows' packed form of 32.0.`third`.`fourth`.
    fn windows_version(third: u64, fourth: u64) -> u64 {
        (32 << 48) | (third << 16) | fourth
    }

    fn nvidia(name: &str, device_id: u32) -> GraphicsCard {
        GraphicsCard {
            name: name.to_string(),
            vendor_id: NVIDIA_VENDOR_ID,
            device_id,
            windows_driver_version: Some(windows_version(16, 2101)),
        }
    }

    fn other_maker() -> GraphicsCard {
        GraphicsCard {
            name: "AMD Radeon".to_string(),
            vendor_id: 0x1002,
            device_id: 0x13C0,
            windows_driver_version: None,
        }
    }

    #[test]
    fn windows_driver_versions_read_as_nvidia_writes_them() {
        let version = DriverVersion::from_windows_version(windows_version(16, 2101));
        assert_eq!(version.to_string(), "621.01");
        let version = DriverVersion::from_windows_version(windows_version(15, 7065));
        assert_eq!(version, OLDEST_DRIVER);
    }

    #[test]
    fn ada_and_blackwell_cards_are_suggested() {
        for (name, device_id) in [
            ("RTX 4090", 0x2684),
            ("RTX 4060 Laptop", 0x28E0),
            ("RTX 5090", 0x2B85),
            ("RTX 5070", 0x2F04),
        ] {
            let advice = card_advice(&[nvidia(name, device_id)]);
            assert_eq!(advice, CardAdvice::Suggested { card: name.to_string() });
            assert!(advice.allows_download());
        }
    }

    #[test]
    fn older_cards_are_not_offered_the_download() {
        // RTX 3090, RTX 3050 and GTX 1080.
        for device_id in [0x2204, 0x25A2, 0x1B80] {
            let advice = card_advice(&[nvidia("older", device_id)]);
            assert_eq!(advice, CardAdvice::CardTooOld { card: "older".to_string() });
            assert!(!advice.allows_download());
        }
    }

    #[test]
    fn a_newer_card_may_try() {
        let advice = card_advice(&[nvidia("next", 0x3100)]);
        assert_eq!(advice, CardAdvice::Untried { card: "next".to_string() });
        assert!(advice.allows_download());
    }

    #[test]
    fn an_old_driver_is_named() {
        let mut card = nvidia("RTX 4070", 0x2786);
        card.windows_driver_version = Some(windows_version(15, 6094));
        let installed = DriverVersion { major: 560, minor: 94 };
        let expected = CardAdvice::DriverTooOld { card: card.name.clone(), installed };
        assert_eq!(card_advice(&[card]), expected);
    }

    #[test]
    fn an_unknown_driver_version_is_not_held_against_the_card() {
        let mut card = nvidia("RTX 4070", 0x2786);
        card.windows_driver_version = None;
        assert!(matches!(card_advice(&[card]), CardAdvice::Suggested { .. }));
    }

    #[test]
    fn the_best_nvidia_card_counts_and_other_makers_do_not() {
        let cards = [other_maker(), nvidia("old", 0x1B80), nvidia("new", 0x2F04)];
        assert_eq!(card_advice(&cards), CardAdvice::Suggested { card: "new".to_string() });
        assert_eq!(card_advice(&[other_maker()]), CardAdvice::NoNvidiaCard);
        assert_eq!(card_advice(&[]), CardAdvice::NoNvidiaCard);
    }
}
