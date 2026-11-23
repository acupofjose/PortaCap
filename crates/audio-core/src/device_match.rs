//! Finds the audio input that belongs to a video capture device.
//!
//! A capture stick shows up as two separate devices: a UVC camera and a USB
//! Audio Class microphone. macOS does not link them, so we match by name:
//! "USB3 Video" goes with "USB3 Audio", "Cam Link 4K" with "Cam Link 4K".
//! A pairing the user picked by hand always wins.

/// Words that say what kind of device it is rather than which device.
const GENERIC_WORDS: [&str; 9] =
    ["video", "audio", "capture", "digital", "device", "input", "microphone", "mic", "interface"];
/// Words that are too common to be strong evidence on their own.
const WEAK_WORDS: [&str; 2] = ["usb", "hd"];

/// Returns the index in `audio_device_names` of the input that most likely
/// belongs to the video device called `video_device_name`.
///
/// `remembered_name` is a pairing the user chose before; it wins if present.
pub fn find_matching_audio_device(
    video_device_name: &str,
    audio_device_names: &[String],
    remembered_name: Option<&str>,
) -> Option<usize> {
    if let Some(remembered) = remembered_name
        && let Some(index) = audio_device_names.iter().position(|name| name == remembered)
    {
        return Some(index);
    }

    let video_words = significant_words(video_device_name);
    audio_device_names
        .iter()
        .enumerate()
        .map(|(index, name)| (index, shared_word_score(&video_words, &significant_words(name))))
        .filter(|(_, score)| *score > 0)
        // `max_by_key` keeps the last maximum; reverse so ties go to the first device.
        .rev()
        .max_by_key(|(_, score)| *score)
        .map(|(index, _)| index)
}

/// Lower-case words of a device name that can tell devices apart: generic words
/// ("audio", "video", ...) are dropped and "usb2"/"usb3" become "usb".
fn significant_words(name: &str) -> Vec<String> {
    name.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .map(normalise_usb_word)
        .filter(|word| !GENERIC_WORDS.contains(&word.as_str()))
        .collect()
}

/// Turns "usb2" and "usb3" into "usb". An MS2130 stick is "USB3 Video" but its audio
/// part is "USB2 Digital Audio" (the audio interface runs at USB 2 speed), so the
/// digit says nothing about which device it is.
fn normalise_usb_word(word: String) -> String {
    let is_usb_version = word.strip_prefix("usb").is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|character| character.is_ascii_digit())
    });
    if is_usb_version { "usb".to_string() } else { word }
}

/// How strongly two names look like the same physical device: 3 points per shared
/// distinctive word, 1 per shared weak word.
fn shared_word_score(video_words: &[String], audio_words: &[String]) -> u32 {
    video_words
        .iter()
        .filter(|word| audio_words.contains(word))
        .map(|word| if WEAK_WORDS.contains(&word.as_str()) { 1 } else { 3 })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn matches_ms2130_pair() {
        let inputs = names(&["MacBook Pro Microphone", "USB3 Audio", "AirPods Pro"]);
        assert_eq!(find_matching_audio_device("USB3 Video", &inputs, None), Some(1));
    }

    #[test]
    fn matches_real_ms2130_names_despite_usb_version_digit() {
        // Names seen on a Mac with a 345f:2133 stick plugged in.
        let inputs = names(&[
            "Matrim Microphone",
            "USB2 Digital Audio",
            "MacBook Pro Microphone",
            "Jump Desktop Microphone",
        ]);
        assert_eq!(find_matching_audio_device("USB3 Video", &inputs, None), Some(1));
    }

    #[test]
    fn matches_elgato_by_brand_words() {
        let inputs = names(&["USB Audio", "Cam Link 4K"]);
        assert_eq!(find_matching_audio_device("Cam Link 4K", &inputs, None), Some(1));
    }

    #[test]
    fn weak_words_still_match_when_nothing_better() {
        let inputs = names(&["MacBook Pro Microphone", "USB Digital Audio"]);
        assert_eq!(find_matching_audio_device("USB Video", &inputs, None), Some(1));
    }

    #[test]
    fn never_matches_the_built_in_microphone() {
        let inputs = names(&["MacBook Pro Microphone"]);
        assert_eq!(find_matching_audio_device("USB3 Video", &inputs, None), None);
    }

    #[test]
    fn remembered_choice_wins() {
        let inputs = names(&["USB3 Audio", "External Mixer"]);
        assert_eq!(
            find_matching_audio_device("USB3 Video", &inputs, Some("External Mixer")),
            Some(1)
        );
    }
}
