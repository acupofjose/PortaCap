//! The iPad's audio session: play and record at once, from the capture card's USB input.
//!
//! On macOS every input can be opened by name. On iPadOS an app first describes what it does
//! with sound (its category) and activates its session; only then are USB inputs offered, and
//! the input the app records from is the session's preferred one. cpal's iOS backend opens
//! "the" input and output and does none of this
//! (<https://developer.apple.com/documentation/avfaudio/avaudiosession>), so the app calls
//! [`configure_audio_session`] and [`prefer_audio_input`] before cpal opens its streams.
//!
//! - Category `playAndRecord` with `defaultToSpeaker`: without that option, play-and-record
//!   apps play through the tiny earpiece speaker of a phone, and on iPad more quietly.
//! - `allowBluetoothA2DP`: headphones such as AirPods play in full quality. Bluetooth headsets
//!   are not used as an input (no `allowBluetoothHFP`), so they never drop to call quality.
//! - Mode `default`: `measurement` would skip any input processing, but iPadOS only honours
//!   `defaultToSpeaker` in the default mode, and a USB input gets no voice processing there.
//! - A preferred rate of 48 kHz (what capture cards send) and an I/O buffer of about 5 ms,
//!   which is what the desktop asks cpal for. Both are requests; iPadOS may pick otherwise.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionModeDefault, AVAudioSessionPortDescription, AVAudioSessionPortUSBAudio,
};
use objc2_foundation::NSError;

/// Capture cards send 48 kHz; matching it avoids resampling on the way in.
const PREFERRED_SAMPLE_RATE_HZ: f64 = 48_000.0;
/// About 256 frames at 48 kHz, as the desktop asks for (`audio-passthrough`).
const PREFERRED_IO_BUFFER_SECONDS: f64 = 0.005;

/// Whether the session's category has been set in this run. Changing the category of an
/// active session that is playing would interrupt it, so it is done once.
static IS_CONFIGURED: AtomicBool = AtomicBool::new(false);

/// An input the audio session offers, such as the capture card or the built-in microphone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInputPort {
    /// The name iPadOS shows, for example "USB3 Video".
    pub name: String,
    /// Whether it is a USB audio device, as capture cards are.
    pub is_usb: bool,
}

/// Why the audio session could not be set up or the input chosen, worded for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSessionError(String);

impl fmt::Display for AudioSessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for AudioSessionError {}

/// Sets the session up for playing the capture card's sound, once per run, and activates it.
/// Activating again is needed after an interruption, which deactivates the session.
///
/// # Errors
/// Returns an error if iPadOS refuses the category or the activation, for example while
/// another app holds the audio hardware during a call.
pub fn configure_audio_session() -> Result<(), AudioSessionError> {
    let session = shared_session();
    let is_new_setup = !IS_CONFIGURED.load(Ordering::Acquire);
    if is_new_setup {
        set_play_and_record(&session)?;
        request_rate_and_buffer(&session);
    }
    // SAFETY: a plain method call on the shared session; activating may block briefly, which
    // is why callers run on a background thread.
    unsafe { session.setActive_error(true) }
        .map_err(|error| failure("could not start the audio session", &error))?;
    if !is_new_setup {
        return Ok(());
    }
    IS_CONFIGURED.store(true, Ordering::Release);
    // SAFETY: plain property reads on the shared session.
    let (sample_rate_hz, io_buffer_seconds) =
        unsafe { (session.sampleRate(), session.IOBufferDuration()) };
    tracing::info!(
        sample_rate_hz,
        io_buffer_ms = io_buffer_seconds * 1000.0,
        "audio session active"
    );
    Ok(())
}

/// Makes the next [`configure_audio_session`] set the session up from scratch, after the
/// media server restarted and lost the setup.
pub(crate) fn forget_audio_session_setup() {
    IS_CONFIGURED.store(false, Ordering::Release);
}

/// The inputs the session offers now. Empty until [`configure_audio_session`] has succeeded,
/// because iPadOS lists inputs only for a session that records.
pub fn audio_input_ports() -> Vec<AudioInputPort> {
    available_inputs()
        .iter()
        .map(|port| AudioInputPort { name: port_name(port), is_usb: is_usb_port(port) })
        .collect()
}

/// Makes the input called `name` the one recorded from. cpal's default input is then that
/// input.
///
/// # Errors
/// Returns an error if no offered input has that name or iPadOS refuses the choice.
pub fn prefer_audio_input(name: &str) -> Result<(), AudioSessionError> {
    let inputs = available_inputs();
    let Some(port) = inputs.iter().find(|port| port_name(port) == name) else {
        return Err(AudioSessionError(format!("audio input \"{name}\" is not connected")));
    };
    // SAFETY: `port` comes from the session's own list of available inputs, as
    // `setPreferredInput:error:` requires.
    unsafe { shared_session().setPreferredInput_error(Some(port)) }
        .map_err(|error| failure("could not choose the audio input", &error))
}

/// The app's shared audio session.
fn shared_session() -> Retained<AVAudioSession> {
    // SAFETY: returns the process-wide singleton; no arguments.
    unsafe { AVAudioSession::sharedInstance() }
}

/// Category `playAndRecord`, mode `default`, speaker and Bluetooth A2DP output.
fn set_play_and_record(session: &AVAudioSession) -> Result<(), AudioSessionError> {
    // SAFETY: reading immutable framework constants that live for the whole process.
    let (category, mode) =
        unsafe { (AVAudioSessionCategoryPlayAndRecord, AVAudioSessionModeDefault) };
    let (Some(category), Some(mode)) = (category, mode) else {
        return Err(AudioSessionError("this iPadOS does not offer play-and-record audio".into()));
    };
    let options = AVAudioSessionCategoryOptions::DefaultToSpeaker
        | AVAudioSessionCategoryOptions::AllowBluetoothA2DP;
    // SAFETY: the category and mode are the framework's own constants, and the options are
    // documented as valid together for `playAndRecord` in the default mode.
    unsafe { session.setCategory_mode_options_error(category, mode, options) }
        .map_err(|error| failure("could not set up audio for playing and recording", &error))
}

/// Asks for 48 kHz and a short I/O buffer. Both are only wishes, so a refusal is logged and
/// otherwise ignored.
fn request_rate_and_buffer(session: &AVAudioSession) {
    // SAFETY: plain setters on the shared session with values in their documented ranges.
    if let Err(error) = unsafe { session.setPreferredSampleRate_error(PREFERRED_SAMPLE_RATE_HZ) } {
        tracing::warn!(error = %error.localizedDescription(), "preferred sample rate refused");
    }
    // SAFETY: as above.
    let buffer = unsafe { session.setPreferredIOBufferDuration_error(PREFERRED_IO_BUFFER_SECONDS) };
    if let Err(error) = buffer {
        tracing::warn!(error = %error.localizedDescription(), "preferred I/O buffer refused");
    }
}

/// The session's available inputs, or none if it offers no list.
fn available_inputs() -> Vec<Retained<AVAudioSessionPortDescription>> {
    // SAFETY: a plain property read on the shared session.
    let Some(inputs) = (unsafe { shared_session().availableInputs() }) else { return Vec::new() };
    inputs.to_vec()
}

/// The port's name as iPadOS shows it.
fn port_name(port: &AVAudioSessionPortDescription) -> String {
    // SAFETY: a plain property read on a port description the session handed out.
    unsafe { port.portName() }.to_string()
}

/// Whether the port is a USB audio device.
fn is_usb_port(port: &AVAudioSessionPortDescription) -> bool {
    // SAFETY: reading an immutable framework constant, and a plain property read on a port
    // description the session handed out.
    let (usb, port_type) = unsafe { (AVAudioSessionPortUSBAudio, port.portType()) };
    usb.is_some_and(|usb| *port_type == *usb)
}

/// `context`, followed by the system's description of `error`.
fn failure(context: &str, error: &NSError) -> AudioSessionError {
    AudioSessionError(format!("{context}: {}", error.localizedDescription()))
}
