//! Plain-language notes on the codecs (pixel formats) a device offers, and which one to pick.
//!
//! The notes follow from the video path: every format reaches the screen as NV12 (the system
//! converts or decodes the others), and the recommendation is the same order automatic mode
//! uses (`FourCc::preference_rank`).

use crate::{FourCc, ModeOptions};

/// What to say about one kind of codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecNote {
    /// The codec's name as the codec list shows it, without the four-character code.
    pub name: String,
    /// What it costs and what it is good for.
    pub detail: &'static str,
    /// True for the best codec at the picked resolution and refresh rate.
    pub is_recommended: bool,
    /// False if the picked resolution and refresh rate do not come in this codec.
    pub is_offered_now: bool,
}

/// One note for each kind of codec the device offers at any size, best first. Formats that read
/// the same (macOS offers two kinds of NV12) share a note.
pub fn codec_notes(options: &ModeOptions) -> Vec<CodecNote> {
    // `pixel_formats` runs best first.
    let recommended = options.pixel_formats.first().map(|&format| name(format));
    let offered_now: Vec<String> = options.pixel_formats.iter().map(|&f| name(f)).collect();
    let mut notes: Vec<CodecNote> = Vec::new();
    for &format in &options.device_pixel_formats {
        let name = name(format);
        if notes.iter().any(|note| note.name == name) {
            continue;
        }
        notes.push(CodecNote {
            detail: detail(format),
            is_recommended: recommended.as_ref() == Some(&name),
            is_offered_now: offered_now.contains(&name),
            name,
        });
    }
    notes
}

/// The description of `format`, or its code if it has none.
fn name(format: FourCc) -> String {
    match format.description() {
        "other" => format.as_text(),
        description => description.to_string(),
    }
}

fn detail(format: FourCc) -> &'static str {
    if format.is_nv12() {
        "Uncompressed, and what PortaCap draws, so it needs the least work and adds the least \
         delay. The best pick when it is offered."
    } else if format == FourCc::YUY2 || format == FourCc::UYVY {
        "Uncompressed, but converted to NV12 before it is drawn, so its extra colour detail does \
         not show. A good pick where NV12 is missing."
    } else if format.is_compressed() {
        "Each frame is a JPEG picture. It needs far less USB bandwidth, so it often reaches \
         higher resolutions and frame rates. Decoding adds some delay and can soften fine detail."
    } else if format == FourCc::BGRA {
        "Uncompressed full colour. It takes the most USB bandwidth and is converted to NV12 \
         before it is drawn."
    } else {
        "A format PortaCap knows little about. Pick one of the others if you can."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Resolution;

    fn options(now: &[FourCc], device: &[FourCc]) -> ModeOptions {
        let full_hd = Resolution { width: 1920, height: 1080 };
        ModeOptions {
            resolutions: vec![full_hd],
            frame_rates: vec![60.0],
            pixel_formats: now.to_vec(),
            device_pixel_formats: device.to_vec(),
            resolution: full_hd,
            frame_rate: 60.0,
            pixel_format: now[0],
        }
    }

    /// Name, recommended and offered now, for short assertions.
    fn flags(notes: &[CodecNote]) -> Vec<(&str, bool, bool)> {
        notes
            .iter()
            .map(|note| (note.name.as_str(), note.is_recommended, note.is_offered_now))
            .collect()
    }

    #[test]
    fn recommends_the_best_codec_of_the_picked_size_and_rate() {
        let device = [FourCc::NV12_VIDEO_RANGE, FourCc::YUY2, FourCc::MJPEG];
        let notes = codec_notes(&options(&[FourCc::YUY2, FourCc::MJPEG], &device));
        assert_eq!(
            flags(&notes),
            [
                ("NV12 (raw)", false, false),
                ("YUV 4:2:2 (raw)", true, true),
                ("MJPEG (compressed)", false, true),
            ]
        );
    }

    #[test]
    fn formats_that_read_the_same_share_a_note() {
        let device = [FourCc::NV12_FULL_RANGE, FourCc::NV12_VIDEO_RANGE];
        let notes = codec_notes(&options(&[FourCc::NV12_VIDEO_RANGE], &device));
        assert_eq!(flags(&notes), [("NV12 (raw)", true, true)]);
    }

    #[test]
    fn every_kind_gets_its_own_words() {
        let device = [
            FourCc::NV12_VIDEO_RANGE,
            FourCc::YUY2,
            FourCc::BGRA,
            FourCc::from_bytes(*b"H264"),
            FourCc::MJPEG,
        ];
        let notes = codec_notes(&options(&[FourCc::MJPEG], &device));
        assert_eq!(notes[3].name, "H264");
        let mut details: Vec<&str> = notes.iter().map(|note| note.detail).collect();
        details.sort_unstable();
        details.dedup();
        assert_eq!(details.len(), device.len());
    }
}
