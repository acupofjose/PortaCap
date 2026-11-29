//! The cpal input and output streams, on their own thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use audio_core::{AudioQuirk, DriftController, GainRamp, InputFixer, PullResampler, StereoFrame};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, Stream, StreamConfig, SupportedBufferSize};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::control::PassthroughControl;
use crate::error::AudioError;

/// Frames per callback we ask the system for: 256 at 48 kHz is 5.3 ms.
/// cpal's default buffer "may be surprisingly large", so we always ask.
const PREFERRED_CALLBACK_FRAMES: u32 = 256;
/// Ring capacity: half a second, far more than we ever aim to hold.
const RING_CAPACITY_FRAMES: usize = 24_000;
/// Test tone feeder: frames pushed per wake-up and time between wake-ups.
const TONE_CHUNK_FRAMES: usize = 240;
const TONE_CHUNK_INTERVAL: Duration = Duration::from_millis(5);

/// Where audio comes from.
#[derive(Debug, Clone)]
pub enum AudioSource {
    /// A real input device, by the name the system gives it.
    Device {
        /// Name as listed by [`input_device_names`].
        name: String,
        /// Known descriptor bug to correct.
        quirk: AudioQuirk,
    },
    /// The fake device's 440/660 Hz tone.
    TestTone,
}

/// Running passthrough. Dropping it stops both streams.
pub struct AudioPassthrough {
    stop_sender: mpsc::Sender<()>,
    stream_thread: Option<JoinHandle<()>>,
    description: String,
}

impl AudioPassthrough {
    /// "input → output" text for the audio panel.
    pub fn description(&self) -> &str {
        &self.description
    }
}

impl Drop for AudioPassthrough {
    fn drop(&mut self) {
        let _ = self.stop_sender.send(());
        if let Some(thread) = self.stream_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("audio thread panicked while stopping");
        }
    }
}

/// Names of every audio input the system knows about.
pub fn input_device_names() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else { return Vec::new() };
    devices.filter_map(|device| device.name().ok()).collect()
}

/// Starts passthrough from `source` to the default output.
///
/// # Errors
/// Returns an error if a device is missing or refuses the stream.
pub fn start_passthrough(
    source: AudioSource,
    control: PassthroughControl,
) -> Result<AudioPassthrough, AudioError> {
    let (setup_sender, setup_receiver) = mpsc::sync_channel(1);
    let (stop_sender, stop_receiver) = mpsc::channel::<()>();
    let stream_thread = thread::Builder::new()
        .name("portacap-audio".into())
        .spawn(move || match build_streams(&source, &control) {
            Ok(running) => {
                let _ = setup_sender.send(Ok(running.description.clone()));
                let _ = stop_receiver.recv();
                running.stop();
                control.mark_running(0, false);
            }
            Err(error) => {
                let _ = setup_sender.send(Err(error));
            }
        })
        .map_err(AudioError::backend)?;
    let description = setup_receiver
        .recv()
        .map_err(|_| AudioError::Backend("the audio thread stopped during setup".into()))??;
    Ok(AudioPassthrough { stop_sender, stream_thread: Some(stream_thread), description })
}

/// Everything that must stay alive while audio plays.
struct RunningStreams {
    _input: Option<Stream>,
    _output: Stream,
    tone_feeder: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    description: String,
}

impl RunningStreams {
    fn stop(self) {
        if let Some((keep_running, feeder)) = self.tone_feeder {
            keep_running.store(false, Ordering::Relaxed);
            let _ = feeder.join();
        }
        // Streams stop when dropped here.
    }
}

/// Opens the input (or test tone) and the default output, joined by a lock-free ring.
/// Runs on the audio thread; the returned streams must stay alive there.
fn build_streams(
    source: &AudioSource,
    control: &PassthroughControl,
) -> Result<RunningStreams, AudioError> {
    let host = cpal::default_host();
    let output_device = host.default_output_device().ok_or(AudioError::NoOutputDevice)?;
    let output_name = output_device.name().unwrap_or_else(|_| "default output".into());
    let (producer, consumer) = RingBuffer::<StereoFrame>::new(RING_CAPACITY_FRAMES);

    let (input_stream, tone_feeder, input_rate_hz, input_name) = match source {
        AudioSource::Device { name, quirk } => {
            let (stream, rate) = build_input_stream(&host, name, *quirk, producer)?;
            (Some(stream), None, rate, name.clone())
        }
        AudioSource::TestTone => {
            let rate = audio_core::CAPTURE_SAMPLE_RATE_HZ;
            (None, Some(spawn_tone_feeder(producer, rate)?), rate, "test tone".to_string())
        }
    };
    control.mark_running(input_rate_hz, true);
    let output_stream = build_output_stream(&output_device, consumer, input_rate_hz, control)?;

    if let Some(stream) = &input_stream {
        stream.play().map_err(AudioError::backend)?;
    }
    output_stream.play().map_err(AudioError::backend)?;
    let description = format!("{input_name} → {output_name}");
    tracing::info!(%description, input_rate_hz, "audio passthrough started");
    Ok(RunningStreams { _input: input_stream, _output: output_stream, tone_feeder, description })
}

/// Opens the named input. Its callback fixes known descriptor bugs, converts to
/// stereo f32 and pushes into the ring without blocking or allocating.
/// Returns the stream and the input's real sample rate.
fn build_input_stream(
    host: &cpal::Host,
    device_name: &str,
    quirk: AudioQuirk,
    mut producer: Producer<StereoFrame>,
) -> Result<(Stream, u32), AudioError> {
    let device = find_input_device(host, device_name)?;
    let supported = device.default_input_config().map_err(AudioError::backend)?;
    let channels = usize::from(supported.channels());
    // A zero-channel config would make the chunking below panic inside the audio
    // callback, which aborts the process. Refuse it here instead.
    if channels == 0 {
        return Err(AudioError::Backend(format!("audio input \"{device_name}\" has no channels")));
    }
    let mut fixer = InputFixer::new(quirk, channels);
    let real_rate_hz = fixer.output_sample_rate(supported.sample_rate().0);
    let config = StreamConfig {
        channels: supported.channels(),
        sample_rate: supported.sample_rate(),
        buffer_size: preferred_buffer_size(supported.buffer_size()),
    };
    let on_error = |error: cpal::StreamError| tracing::warn!(%error, "audio input stream error");
    // Pushing into a full ring drops the frame: better a tiny glitch than
    // unbounded delay. The drift controller keeps the ring far from full.
    let stream = match supported.sample_format() {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |samples: &[f32], _| {
                fixer.process(samples, |frame| {
                    let _ = producer.push(frame);
                });
            },
            on_error,
            None,
        ),
        SampleFormat::I16 => {
            // Convert in fixed chunks into a buffer allocated here, never in the callback.
            let chunk_samples = channels * 128;
            let mut scratch = vec![0.0_f32; chunk_samples];
            device.build_input_stream(
                &config,
                move |samples: &[i16], _| {
                    for chunk in samples.chunks(chunk_samples) {
                        for (converted, &sample) in scratch.iter_mut().zip(chunk) {
                            *converted = f32::from(sample) / 32_768.0;
                        }
                        fixer.process(&scratch[..chunk.len()], |frame| {
                            let _ = producer.push(frame);
                        });
                    }
                },
                on_error,
                None,
            )
        }
        other => return Err(AudioError::UnsupportedSampleFormat(format!("{other:?}"))),
    }
    .map_err(AudioError::backend)?;
    Ok((stream, real_rate_hz))
}

/// The input called `device_name`.
#[cfg(not(target_os = "ios"))]
fn find_input_device(host: &cpal::Host, device_name: &str) -> Result<cpal::Device, AudioError> {
    host.input_devices()
        .map_err(AudioError::backend)?
        .find(|device| device.name().is_ok_and(|name| name == device_name))
        .ok_or_else(|| AudioError::InputNotFound(device_name.to_string()))
}

/// On iPadOS cpal offers one input, "Default Device": whichever input the audio session
/// prefers. The app makes `device_name` the preferred input before audio starts
/// (`capture_macos::prefer_audio_input`), so the name is only used in messages here.
#[cfg(target_os = "ios")]
fn find_input_device(host: &cpal::Host, device_name: &str) -> Result<cpal::Device, AudioError> {
    host.default_input_device().ok_or_else(|| AudioError::InputNotFound(device_name.to_string()))
}

/// Opens the default output. Its callback pulls from the ring, resamples with drift
/// correction to keep the ring near its target depth, and applies volume.
fn build_output_stream(
    device: &cpal::Device,
    consumer: Consumer<StereoFrame>,
    input_rate_hz: u32,
    control: &PassthroughControl,
) -> Result<Stream, AudioError> {
    let supported = device.default_output_config().map_err(AudioError::backend)?;
    if supported.sample_format() != SampleFormat::F32 {
        return Err(AudioError::UnsupportedSampleFormat(format!(
            "{:?}",
            supported.sample_format()
        )));
    }
    // `render` walks the buffer in chunks of `channels`; zero would panic in the callback.
    if supported.channels() == 0 {
        return Err(AudioError::Backend("the audio output has no channels".into()));
    }
    let output_rate_hz = supported.sample_rate().0;
    let config = StreamConfig {
        channels: supported.channels(),
        sample_rate: supported.sample_rate(),
        buffer_size: preferred_buffer_size(supported.buffer_size()),
    };
    let mut renderer = OutputRenderer {
        consumer,
        resampler: PullResampler::new(input_rate_hz, output_rate_hz),
        drift: DriftController::new(control.target_fill_frames()),
        gain: GainRamp::new(output_rate_hz, control.volume()),
        control: control.clone(),
        channels: usize::from(supported.channels()),
        is_buffering: true,
    };
    device
        .build_output_stream(
            &config,
            move |output: &mut [f32], _| renderer.render(output),
            |error: cpal::StreamError| tracing::warn!(%error, "audio output stream error"),
            None,
        )
        .map_err(AudioError::backend)
}

/// State owned by the output callback.
struct OutputRenderer {
    consumer: Consumer<StereoFrame>,
    resampler: PullResampler,
    drift: DriftController,
    gain: GainRamp,
    control: PassthroughControl,
    channels: usize,
    /// True while (re)filling the ring after start or an underrun. We play
    /// silence until the target depth is reached, so one underrun does not
    /// turn into a stream of crackles.
    is_buffering: bool,
}

impl OutputRenderer {
    fn render(&mut self, output: &mut [f32]) {
        let fill = self.consumer.slots();
        self.control.record_fill(fill);
        self.drift.set_target(self.control.target_fill_frames());
        self.gain.set(self.control.volume(), self.control.is_muted());

        let target = self.drift.target_fill_frames();
        if self.is_buffering && fill >= target {
            self.is_buffering = false;
            self.skip_frames(fill - target);
        }
        if !self.is_buffering {
            self.resampler.set_correction(self.drift.update(fill));
        }
        for output_frame in output.chunks_exact_mut(self.channels) {
            let frame = self.next_frame();
            let [left, right] = self.gain.apply(frame);
            output_frame.fill(0.0);
            output_frame[0] = left;
            if let Some(second) = output_frame.get_mut(1) {
                *second = right;
            } else {
                // Mono output: mix both channels.
                output_frame[0] = f32::midpoint(left, right);
            }
        }
    }

    /// Throws away the `count` oldest frames. Done once when playing starts or resumes:
    /// sound that piled up while the output was still opening (on iPadOS the first output can
    /// take seconds) would otherwise play late, and the drift correction only drains it over
    /// many seconds. Reading a chunk does not allocate.
    fn skip_frames(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        if let Ok(chunk) = self.consumer.read_chunk(count) {
            chunk.commit_all();
        }
    }

    fn next_frame(&mut self) -> StereoFrame {
        if self.is_buffering {
            return [0.0; 2];
        }
        let consumer = &mut self.consumer;
        if let Some(frame) = self.resampler.next_frame(|| consumer.pop().ok()) {
            return frame;
        }
        self.is_buffering = true;
        self.control.record_underrun();
        [0.0; 2]
    }
}

/// Feeds the test tone into the ring in small timed chunks, like a real
/// input callback would.
fn spawn_tone_feeder(
    mut producer: Producer<StereoFrame>,
    sample_rate_hz: u32,
) -> Result<(Arc<AtomicBool>, JoinHandle<()>), AudioError> {
    let keep_running = Arc::new(AtomicBool::new(true));
    let still_running = Arc::clone(&keep_running);
    let feeder = thread::Builder::new()
        .name("portacap-test-tone".into())
        .spawn(move || {
            let mut tone = fake_capture::TestTone::new(sample_rate_hz);
            // Sleep until an absolute deadline, not for a fixed time after each push:
            // `thread::sleep` always overshoots, so a relative sleep delivers fewer
            // than 48 000 frames per second and the output ring slowly runs dry.
            let mut next_wake = Instant::now();
            while still_running.load(Ordering::Relaxed) {
                for _ in 0..TONE_CHUNK_FRAMES {
                    let _ = producer.push(tone.next_frame());
                }
                next_wake += TONE_CHUNK_INTERVAL;
                thread::sleep(next_wake.saturating_duration_since(Instant::now()));
            }
        })
        .map_err(AudioError::backend)?;
    Ok((keep_running, feeder))
}

/// Our preferred callback size, clamped to what the device allows. A range of 0 to 0 is what
/// cpal's iOS backend reports: it takes no fixed size at all and refuses every stream that
/// asks for one ("The requested stream configuration is not supported"). There the audio
/// session sets the buffer length instead (`capture_macos::configure_audio_session`).
fn preferred_buffer_size(supported: &SupportedBufferSize) -> BufferSize {
    match supported {
        SupportedBufferSize::Range { max: 0, .. } | SupportedBufferSize::Unknown => {
            BufferSize::Default
        }
        SupportedBufferSize::Range { min, max } => {
            BufferSize::Fixed(PREFERRED_CALLBACK_FRAMES.clamp(*min, *max))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_range_gets_our_size_within_it() {
        let range = SupportedBufferSize::Range { min: 64, max: 4096 };
        assert_eq!(preferred_buffer_size(&range), BufferSize::Fixed(PREFERRED_CALLBACK_FRAMES));
        let small = SupportedBufferSize::Range { min: 512, max: 4096 };
        assert_eq!(preferred_buffer_size(&small), BufferSize::Fixed(512));
    }

    #[test]
    fn no_size_is_asked_for_when_none_can_be_chosen() {
        let ios = SupportedBufferSize::Range { min: 0, max: 0 };
        assert_eq!(preferred_buffer_size(&ios), BufferSize::Default);
        assert_eq!(preferred_buffer_size(&SupportedBufferSize::Unknown), BufferSize::Default);
    }
}
