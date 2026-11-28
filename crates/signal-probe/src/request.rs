//! The one command PortaCap sends to a capture chip: "read memory".
//!
//! The request is HID feature report 1: the report id, the command `0xB5`, a big-endian
//! address and zeros. The reply, fetched as the same report, repeats those first four bytes
//! and follows them with the memory at that address. Format as used by
//! <https://github.com/rhgndf/ms2130-video-analyzer> (there with report id 0) and
//! <https://github.com/danilobreda/ms2131-1440p-firmware> (report id 1), and seen to work on
//! a 345f:2133 stick on 2026-11-27.

use std::fmt;

/// Bytes in a request and in the part of the reply that is used: report id and 8 data bytes.
pub const REQUEST_BYTES: usize = 9;
/// Length of the largest feature report on the tested stick. Windows wants buffers of this
/// size whichever report is meant.
pub const FEATURE_REPORT_BYTES: usize = 4096;
/// The feature report that carries memory commands.
const REPORT_ID: u8 = 1;
/// "Read memory". The chip's other commands, which write, have no constant on purpose.
const READ_COMMAND: u8 = 0xB5;
/// Report id, command and address: what a reply repeats.
const ECHOED_BYTES: usize = 4;

/// The memory addresses PortaCap reads: nothing else can be asked for. Each holds two
/// little-endian 16-bit words. Addresses from
/// <https://github.com/rhgndf/ms2130-video-analyzer>.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum TimingRegister {
    /// Second word: duration of one HDMI line in ticks of a 384 MHz clock.
    LinePeriod = 0xE148,
    /// Second word: pixels per line including blanking.
    HorizontalTotal = 0xE14C,
    /// First word: a second copy of the picture width.
    WidthCopy = 0xE150,
    /// First word: a second copy of the picture height.
    HeightCopy = 0xE168,
    /// First word: lines per frame including blanking.
    VerticalTotal = 0xE170,
    /// Picture width, then horizontal blanking.
    WidthAndHorizontalBlank = 0xE184,
    /// Picture height, then vertical blanking.
    HeightAndVerticalBlank = 0xE18C,
}

/// A request to read one [`TimingRegister`]. The bytes are private, so a channel that takes
/// this type can only ever be given a read command.
#[derive(Debug, Clone, Copy)]
pub struct ReadRequest {
    register: TimingRegister,
    bytes: [u8; REQUEST_BYTES],
}

impl ReadRequest {
    /// The request that reads `register`.
    pub fn new(register: TimingRegister) -> Self {
        let [high, low] = (register as u16).to_be_bytes();
        let mut bytes = [0; REQUEST_BYTES];
        bytes[..ECHOED_BYTES].copy_from_slice(&[REPORT_ID, READ_COMMAND, high, low]);
        Self { register, bytes }
    }

    /// The register being read.
    pub fn register(&self) -> TimingRegister {
        self.register
    }

    /// The feature report to send. Its first byte is the report id.
    pub fn bytes(&self) -> &[u8; REQUEST_BYTES] {
        &self.bytes
    }

    /// The two words in `reply`.
    ///
    /// # Errors
    /// [`ProbeError::UnexpectedReply`] when the reply does not answer this request, for
    /// example because another program used the interface in between.
    pub fn words_from_reply(&self, reply: &[u8; REQUEST_BYTES]) -> Result<[u16; 2], ProbeError> {
        if reply[..ECHOED_BYTES] != self.bytes[..ECHOED_BYTES] {
            return Err(ProbeError::UnexpectedReply(self.register));
        }
        Ok([u16::from_le_bytes([reply[4], reply[5]]), u16::from_le_bytes([reply[6], reply[7]])])
    }
}

/// A way to exchange feature reports with a capture chip; each system backend has its own.
pub trait RegisterChannel {
    /// Sends `request` as a feature report and returns the start of the chip's reply.
    ///
    /// # Errors
    /// [`ProbeError::Channel`] with the system's message when either transfer fails.
    fn exchange(&mut self, request: &ReadRequest) -> Result<[u8; REQUEST_BYTES], ProbeError>;
}

/// Why the HDMI input could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    /// The device is not on the list of tested models, so nothing was sent.
    NotAllowed,
    /// The system could not send or receive a report.
    Channel(String),
    /// The reply did not repeat the request.
    UnexpectedReply(TimingRegister),
    /// The numbers do not describe a video signal: no input, an input the registers do not
    /// cover, or a change of input while reading.
    Implausible,
}

impl fmt::Display for ProbeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAllowed => write!(formatter, "this device is not on the tested list"),
            Self::Channel(message) => write!(formatter, "HID transfer failed: {message}"),
            Self::UnexpectedReply(register) => {
                write!(formatter, "unexpected reply when reading {register:?}")
            }
            Self::Implausible => write!(formatter, "the timing read does not make sense"),
        }
    }
}

impl std::error::Error for ProbeError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_a_read_of_the_register_address() {
        let request = ReadRequest::new(TimingRegister::WidthAndHorizontalBlank);
        assert_eq!(request.bytes(), &[1, 0xB5, 0xE1, 0x84, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_reply_that_repeats_the_request_gives_two_words() {
        let request = ReadRequest::new(TimingRegister::WidthAndHorizontalBlank);
        // Captured from the tested stick with a 2560×1440 input.
        let reply = [1, 0xB5, 0xE1, 0x84, 0x00, 0x0A, 0xA0, 0x00, 0];
        assert_eq!(request.words_from_reply(&reply), Ok([2560, 160]));
    }

    #[test]
    fn a_reply_to_another_request_is_refused() {
        let register = TimingRegister::WidthAndHorizontalBlank;
        let reply = [1, 0xB5, 0xE1, 0x8C, 0xA0, 0x05, 0x29, 0x00, 0];
        assert_eq!(
            ReadRequest::new(register).words_from_reply(&reply),
            Err(ProbeError::UnexpectedReply(register))
        );
    }
}
