//! Sound output through the system's default device, and reading sound files, with a safe interface.

use crate::ffi::{self, AudioBuffers, AudioComponentDescription, AudioFormat, RenderCallbackEntry};
use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

/// Frames per second. The system converts to whatever the device wants.
pub const SAMPLE_RATE: u32 = 48_000;

const SCOPE_GLOBAL: u32 = 0;
const SCOPE_INPUT: u32 = 1;
const PROPERTY_FORMAT: u32 = 8;
const PROPERTY_CALLBACK: u32 = 23;
const FORMAT_FLOAT_PACKED: u32 = 1 | 8;

/// Fills a buffer with frames of two samples, left and right. Runs on a thread of the system that
/// must never wait, so it should neither allocate nor lock.
type Render = Box<dyn FnMut(&mut [[f32; 2]]) + Send>;

/// Plays sound until it is dropped. Follows the user to another device.
pub struct Output {
    unit: *mut c_void,
    /// Boxed twice, so that a thin pointer to it can go through C. Freed when dropped.
    render: *mut Render,
}

// SAFETY: Audio units may be used from any thread, one at a time, and `Output` is not `Sync`.
unsafe impl Send for Output {}

/// SAFETY: The system passes the `context` given along with the callback, which is the `render` of
/// an `Output` and outlives the callback, and a buffer for `frames` frames in the format asked for.
unsafe extern "C" fn callback(
    context: *mut c_void,
    _flags: *mut u32,
    _time: *const c_void,
    _bus: u32,
    frames: u32,
    buffers: *mut AudioBuffers,
) -> i32 {
    unsafe {
        let render = &mut *context.cast::<Render>();
        let buffer = &*buffers;
        if !buffer.data.is_null() {
            let frames = (frames as usize).min(buffer.bytes as usize / size_of::<[f32; 2]>());
            render(std::slice::from_raw_parts_mut(buffer.data.cast(), frames));
        }
    }
    0
}

const fn code(text: [u8; 4]) -> u32 {
    u32::from_be_bytes(text)
}

/// Channels that take turns, as floats, at [`SAMPLE_RATE`].
fn floats(channels: u32) -> AudioFormat {
    AudioFormat {
        sample_rate: f64::from(SAMPLE_RATE),
        format: code(*b"lpcm"),
        flags: FORMAT_FLOAT_PACKED,
        bytes_per_packet: channels * 4,
        frames_per_packet: 1,
        bytes_per_frame: channels * 4,
        channels,
        bits_per_channel: 32,
        reserved: 0,
    }
}

/// Closes a sound file when dropped.
struct File(*mut c_void);

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: The file was opened and is not used afterwards.
        unsafe { ffi::ExtAudioFileDispose(self.0) };
    }
}

/// Reads a sound file of any kind that macOS knows into one channel at [`SAMPLE_RATE`].
pub fn read(path: &Path) -> Result<Vec<f32>, String> {
    const FILE_FORMAT: u32 = code(*b"ffmt");
    const CLIENT_FORMAT: u32 = code(*b"cfmt");
    const FRAMES: usize = 8192;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: All pointers are to live values of the types that the functions expect, along with
    // their true sizes. `file` is closed on every way out.
    unsafe {
        let length = bytes.len() as isize;
        let url = ffi::CFURLCreateFromFileSystemRepresentation(null(), bytes.as_ptr(), length, 0);
        if url.is_null() {
            return Err("the path makes no sense".into());
        }
        let mut file = null_mut();
        let status = ffi::ExtAudioFileOpenURL(url, &mut file);
        ffi::CFRelease(url);
        check(status, "opening the sound file")?;
        let file = File(file);
        let mut format = AudioFormat::default();
        let mut size = size_of::<AudioFormat>() as u32;
        let data = (&raw mut format).cast();
        let status = ffi::ExtAudioFileGetProperty(file.0, FILE_FORMAT, &mut size, data);
        check(status, "reading the sound format")?;
        let channels = format.channels.clamp(1, 8);
        let format = floats(channels);
        let data = (&raw const format).cast();
        let status = ffi::ExtAudioFileSetProperty(file.0, CLIENT_FORMAT, size, data);
        check(status, "converting the sound file")?;

        let mut out = Vec::new();
        let mut buffer = vec![0.0f32; FRAMES * channels as usize];
        loop {
            let mut frames = FRAMES as u32;
            let mut buffers = AudioBuffers {
                count: 1,
                padding: 0,
                channels,
                bytes: size_of_val(&buffer[..]) as u32,
                data: buffer.as_mut_ptr().cast(),
            };
            let status = ffi::ExtAudioFileRead(file.0, &mut frames, &mut buffers);
            check(status, "reading the sound file")?;
            if frames == 0 {
                return Ok(out);
            }
            let read = &buffer[..frames as usize * channels as usize];
            let mono = |frame: &[f32]| frame.iter().sum::<f32>() / channels as f32;
            out.extend(read.chunks_exact(channels as usize).map(mono));
        }
    }
}

fn check(status: i32, action: &str) -> Result<(), String> {
    match status {
        0 => Ok(()),
        _ => Err(format!("{action} failed with status {status}")),
    }
}

impl Output {
    /// Starts to play what `render` produces.
    pub fn open(render: impl FnMut(&mut [[f32; 2]]) + Send + 'static) -> Result<Self, String> {
        let description = AudioComponentDescription {
            kind: code(*b"auou"),
            subtype: code(*b"def "),
            manufacturer: code(*b"appl"),
            flags: 0,
            flags_mask: 0,
        };
        let format = floats(2);
        // SAFETY: All pointers are to live values of the types that the functions expect. `output`
        // owns the unit and `render` from the start, so errors clean up.
        unsafe {
            let component = ffi::AudioComponentFindNext(null_mut(), &description);
            if component.is_null() {
                return Err("there is no sound output".into());
            }
            let mut unit = null_mut();
            let status = ffi::AudioComponentInstanceNew(component, &mut unit);
            check(status, "opening the sound output")?;
            let output = Self {
                unit,
                render: Box::into_raw(Box::new(Box::new(render))),
            };
            let entry = RenderCallbackEntry {
                callback,
                context: output.render.cast(),
            };
            output.set(PROPERTY_FORMAT, SCOPE_INPUT, &format)?;
            output.set(PROPERTY_CALLBACK, SCOPE_GLOBAL, &entry)?;
            check(ffi::AudioUnitInitialize(unit), "preparing the sound output")?;
            check(ffi::AudioOutputUnitStart(unit), "starting the sound output")?;
            Ok(output)
        }
    }

    /// # Safety
    /// `T` must be the type that the property has.
    unsafe fn set<T>(&self, property: u32, scope: u32, value: &T) -> Result<(), String> {
        let status = unsafe {
            let data = std::ptr::from_ref(value).cast();
            let size = size_of::<T>() as u32;
            ffi::AudioUnitSetProperty(self.unit, property, scope, 0, data, size)
        };
        check(status, "setting up the sound output")
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: Stopping waits for a running callback, so nobody uses `render` afterwards.
        unsafe {
            ffi::AudioOutputUnitStop(self.unit);
            ffi::AudioUnitUninitialize(self.unit);
            ffi::AudioComponentInstanceDispose(self.unit);
            drop(Box::from_raw(self.render));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::time::Duration;

    #[test]
    fn files_are_read_into_one_channel_at_the_right_rate() {
        // A WAV file with a second of two channels at 24 kHz, one of them silent.
        let samples: Vec<i16> = (0..24_000)
            .flat_map(|i| [((i as f32 * 0.1).sin() * 16_000.0) as i16, 0])
            .collect();
        let size = samples.len() as u32 * 2;
        let mut bytes = Vec::from(*b"RIFF");
        bytes.extend((36 + size).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        for number in [16u32, 0x0002_0001, 24_000, 96_000, 0x0010_0004] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(b"data");
        bytes.extend(size.to_le_bytes());
        bytes.extend(samples.iter().flat_map(|x| x.to_le_bytes()));
        let path = std::env::temp_dir().join(format!("brick-sys-{}.wav", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let sound = read(&path);
        std::fs::write(&path, "not a sound").unwrap();
        let broken = read(&path);
        std::fs::remove_file(&path).unwrap();
        let sound = sound.unwrap();
        assert!(
            sound.len().abs_diff(48_000) < 100,
            "{} samples",
            sound.len()
        );
        let peak = sound.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
        assert!((peak - 16_000.0 / 32_768.0 / 2.0).abs() < 0.02, "{peak}");
        assert!(broken.is_err() && read(&path).is_err());
    }

    /// Plays silence for a moment. Computers without a sound device may say so instead.
    #[test]
    fn the_device_asks_for_sound_until_it_is_closed() {
        let frames = Arc::new(AtomicUsize::new(0));
        let counter = frames.clone();
        let output = Output::open(move |out| {
            out.fill([0.0; 2]);
            counter.fetch_add(out.len(), Relaxed);
        });
        let output = match output {
            Ok(output) => output,
            Err(e) => return println!("no sound here: {e}"),
        };
        std::thread::sleep(Duration::from_millis(500));
        drop(output);
        let played = frames.load(Relaxed);
        println!("{played} frames in half a second");
        assert!(played > 0, "never asked for sound");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(frames.load(Relaxed), played, "still playing");
        assert_eq!(Arc::strong_count(&frames), 1, "the callback was not freed");
    }
}
