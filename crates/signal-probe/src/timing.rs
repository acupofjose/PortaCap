//! Turns register values into the HDMI input timing, and refuses values that do not agree
//! with each other.
//!
//! Nothing official describes these registers, so a reading is only believed when the totals
//! equal picture plus blanking, both copies of the picture size match, the line period holds
//! still and the result is in the range of real video. Interlaced input has not been tried.

use capture_core::{UsbIds, VendorTiming};

use crate::request::{ProbeError, ReadRequest, RegisterChannel, TimingRegister};
use crate::{ProbeSupport, supported_probe};

/// The clock that the chip counts a line's duration in.
const LINE_CLOCK_HZ: f64 = 384e6;
/// How far two readings of the line period may differ. One tick was seen on a steady input.
const LINE_PERIOD_TOLERANCE_TICKS: u16 = 4;
/// Picture widths a real HDMI signal can have.
const PLAUSIBLE_WIDTHS: std::ops::RangeInclusive<u16> = 320..=4096;
/// Picture heights a real HDMI signal can have.
const PLAUSIBLE_HEIGHTS: std::ops::RangeInclusive<u16> = 200..=2400;
/// Refresh rates a real HDMI signal can have.
const PLAUSIBLE_REFRESH_HZ: std::ops::RangeInclusive<f64> = 20.0..=250.0;
/// Sizes that are really 4K pictures counted at half their width. At 50 and 60 Hz, HDMI can
/// carry 4K as YCbCr 4:2:0, two pixels to a clock tick, and every horizontal count is then half
/// that of the picture. No source sends these sizes as pictures of their own.
const HALF_WIDTH_4K_SIZES: [(u16, u16); 2] = [(1920, 2160), (2048, 2160)];

/// The register values one reading is made of.
#[derive(Debug, Clone, Copy)]
struct RawTiming {
    width: u16,
    horizontal_blank: u16,
    height: u16,
    vertical_blank: u16,
    horizontal_total: u16,
    vertical_total: u16,
    width_copy: u16,
    height_copy: u16,
    /// Read before and after the other values, to notice a change of input in between.
    line_periods_ticks: [u16; 2],
}

/// Reads the HDMI input timing of the device with `usb_ids` through `channel`.
///
/// # Errors
/// [`ProbeError::NotAllowed`], without sending anything, for a device that
/// [`supported_probe`] does not call readable. Otherwise the channel's error, or
/// [`ProbeError::UnexpectedReply`] or [`ProbeError::Implausible`] for answers that cannot be
/// trusted.
pub fn read_input_timing(
    usb_ids: Option<UsbIds>,
    channel: &mut impl RegisterChannel,
) -> Result<VendorTiming, ProbeError> {
    if !matches!(supported_probe(usb_ids), ProbeSupport::Readable { .. }) {
        return Err(ProbeError::NotAllowed);
    }
    decode(read_registers(channel)?).ok_or(ProbeError::Implausible)
}

/// Reads every register of one timing, stopping at the first failure.
fn read_registers(channel: &mut impl RegisterChannel) -> Result<RawTiming, ProbeError> {
    let mut read = |register| {
        let request = ReadRequest::new(register);
        request.words_from_reply(&channel.exchange(&request)?)
    };
    let [_, first_period] = read(TimingRegister::LinePeriod)?;
    let [width, horizontal_blank] = read(TimingRegister::WidthAndHorizontalBlank)?;
    let [height, vertical_blank] = read(TimingRegister::HeightAndVerticalBlank)?;
    let [_, horizontal_total] = read(TimingRegister::HorizontalTotal)?;
    let [vertical_total, _] = read(TimingRegister::VerticalTotal)?;
    let [width_copy, _] = read(TimingRegister::WidthCopy)?;
    let [height_copy, _] = read(TimingRegister::HeightCopy)?;
    let [_, second_period] = read(TimingRegister::LinePeriod)?;
    Ok(RawTiming {
        width,
        horizontal_blank,
        height,
        vertical_blank,
        horizontal_total,
        vertical_total,
        width_copy,
        height_copy,
        line_periods_ticks: [first_period, second_period],
    })
}

/// The timing `raw` describes, or `None` if its values disagree or are not real video.
fn decode(raw: RawTiming) -> Option<VendorTiming> {
    let [first_period, second_period] = raw.line_periods_ticks;
    let is_consistent = raw.width.checked_add(raw.horizontal_blank) == Some(raw.horizontal_total)
        && raw.height.checked_add(raw.vertical_blank) == Some(raw.vertical_total)
        && raw.width == raw.width_copy
        && raw.height == raw.height_copy
        && first_period.abs_diff(second_period) <= LINE_PERIOD_TOLERANCE_TICKS;
    let is_video_sized =
        PLAUSIBLE_WIDTHS.contains(&raw.width) && PLAUSIBLE_HEIGHTS.contains(&raw.height);
    if !is_consistent || !is_video_sized || second_period == 0 {
        return None;
    }
    let lines_per_second = LINE_CLOCK_HZ / f64::from(second_period);
    let refresh_hz = lines_per_second / f64::from(raw.vertical_total);
    let pixels_per_count = pixels_per_horizontal_count(raw.width, raw.height);
    let pixels_per_line = u32::from(raw.horizontal_total) * pixels_per_count;
    PLAUSIBLE_REFRESH_HZ.contains(&refresh_hz).then(|| VendorTiming {
        width: u32::from(raw.width) * pixels_per_count,
        height: u32::from(raw.height),
        refresh_hz,
        pixel_clock_mhz: Some(lines_per_second * f64::from(pixels_per_line) / 1e6),
    })
}

/// How many picture pixels each of the chip's horizontal counts stands for: 2 for the sizes in
/// [`HALF_WIDTH_4K_SIZES`], else 1.
fn pixels_per_horizontal_count(width: u16, height: u16) -> u32 {
    if HALF_WIDTH_4K_SIZES.contains(&(width, height)) { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::REQUEST_BYTES;

    const STICK: Option<UsbIds> = Some(UsbIds { vendor_id: 0x345f, product_id: 0x2133 });

    /// Read from the tested stick with the console set to 1080p.
    fn full_hd() -> RawTiming {
        RawTiming {
            width: 1920,
            horizontal_blank: 280,
            height: 1080,
            vertical_blank: 45,
            horizontal_total: 2200,
            vertical_total: 1125,
            width_copy: 1920,
            height_copy: 1080,
            line_periods_ticks: [5694, 5695],
        }
    }

    /// Answers like a chip holding `raw`, and counts what it was asked.
    struct FakeChip {
        raw: RawTiming,
        requests: usize,
    }

    impl RegisterChannel for FakeChip {
        fn exchange(&mut self, request: &ReadRequest) -> Result<[u8; REQUEST_BYTES], ProbeError> {
            self.requests += 1;
            let raw = self.raw;
            let words = match request.register() {
                TimingRegister::LinePeriod => [3, raw.line_periods_ticks[1]],
                TimingRegister::HorizontalTotal => [112, raw.horizontal_total],
                TimingRegister::WidthCopy => [raw.width_copy, 0],
                TimingRegister::HeightCopy => [raw.height_copy, 0],
                TimingRegister::VerticalTotal => [raw.vertical_total, 0],
                TimingRegister::WidthAndHorizontalBlank => [raw.width, raw.horizontal_blank],
                TimingRegister::HeightAndVerticalBlank => [raw.height, raw.vertical_blank],
            };
            let mut reply = *request.bytes();
            reply[4..6].copy_from_slice(&words[0].to_le_bytes());
            reply[6..8].copy_from_slice(&words[1].to_le_bytes());
            Ok(reply)
        }
    }

    #[test]
    fn reads_a_full_hd_input() {
        let mut chip = FakeChip { raw: full_hd(), requests: 0 };
        let timing = read_input_timing(STICK, &mut chip).expect("a timing");
        assert_eq!((timing.width, timing.height), (1920, 1080));
        assert!((timing.refresh_hz - 59.94).abs() < 0.01, "{}", timing.refresh_hz);
        let clock = timing.pixel_clock_mhz.expect("a pixel clock");
        assert!((clock - 148.35).abs() < 0.05, "{clock}");
    }

    #[test]
    fn reads_a_quad_hd_input() {
        let raw = RawTiming {
            width: 2560,
            horizontal_blank: 160,
            height: 1440,
            vertical_blank: 41,
            horizontal_total: 2720,
            vertical_total: 1481,
            width_copy: 2560,
            height_copy: 1440,
            line_periods_ticks: [4326, 4326],
        };
        let timing = decode(raw).expect("a timing");
        assert_eq!((timing.width, timing.height), (2560, 1440));
        assert!((timing.refresh_hz - 59.94).abs() < 0.01, "{}", timing.refresh_hz);
    }

    /// A 4K timing at 59.94 Hz as the chip counts it, with every horizontal value halved. Not
    /// read from the stick register by register: these are the standard timings, halved. With a
    /// 4K source the stick reported 1920×2160.
    fn half_width_4k(width: u16, horizontal_blank: u16) -> RawTiming {
        RawTiming {
            width,
            horizontal_blank,
            height: 2160,
            vertical_blank: 90,
            horizontal_total: width + horizontal_blank,
            vertical_total: 2250,
            width_copy: width,
            height_copy: 2160,
            line_periods_ticks: [2847, 2847],
        }
    }

    #[test]
    fn restores_the_width_of_a_4k_input_counted_at_half_width() {
        let timing = decode(half_width_4k(1920, 280)).expect("a timing");
        assert_eq!((timing.width, timing.height), (3840, 2160));
        assert!((timing.refresh_hz - 59.94).abs() < 0.02, "{}", timing.refresh_hz);
        let clock = timing.pixel_clock_mhz.expect("a pixel clock");
        assert!((clock - 593.4).abs() < 0.2, "{clock}");

        let cinema = decode(half_width_4k(2048, 152)).expect("a timing");
        assert_eq!((cinema.width, cinema.height), (4096, 2160));
    }

    #[test]
    fn sends_nothing_to_a_device_that_is_not_on_the_list() {
        let mut chip = FakeChip { raw: full_hd(), requests: 0 };
        let other = Some(UsbIds { vendor_id: 0x534d, product_id: 0x2130 });
        assert_eq!(read_input_timing(other, &mut chip), Err(ProbeError::NotAllowed));
        assert_eq!(chip.requests, 0);
    }

    #[test]
    fn refuses_values_that_disagree() {
        let disagreeing = [
            RawTiming { horizontal_total: 2201, ..full_hd() },
            RawTiming { vertical_total: 1126, ..full_hd() },
            RawTiming { width_copy: 1280, ..full_hd() },
            RawTiming { height_copy: 720, ..full_hd() },
            RawTiming { line_periods_ticks: [5694, 4326], ..full_hd() },
        ];
        for raw in disagreeing {
            assert_eq!(decode(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn refuses_empty_and_unreadable_memory() {
        for value in [0, u16::MAX] {
            let raw = RawTiming {
                width: value,
                horizontal_blank: value,
                height: value,
                vertical_blank: value,
                horizontal_total: value,
                vertical_total: value,
                width_copy: value,
                height_copy: value,
                line_periods_ticks: [value; 2],
            };
            assert_eq!(decode(raw), None, "{value}");
        }
    }

    #[test]
    fn refuses_an_impossible_refresh_rate() {
        let raw = RawTiming { line_periods_ticks: [100, 100], ..full_hd() };
        assert_eq!(decode(raw), None);
    }
}
