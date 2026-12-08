//! Notification sounds. Desktop notification servers don't let an app pick the
//! sound, so Notidesk plays it itself with GStreamer when it shows a
//! notification. GStreamer is used directly with an audio-only `playbin`:
//! `gtk::MediaFile` always builds GTK's GL video sink, which aborts the process
//! on systems without a GLES library. The built-in sounds are synthesized, so no audio files
//! (or their licenses) ship with the app; imported sounds are copied to the
//! data folder.

use crate::i18n::{tr, trf};
use crate::models::{new_id, CustomSound, Settings};
use gio::prelude::*;
use gst::prelude::*;
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

/// Built-in sounds: settings key and English label. Order drives the pickers.
pub const BUILT_IN: [(&str, &str); 6] = [
    ("Default", "Default (Chime)"),
    ("Ping", "Ping"),
    ("Pop", "Pop"),
    ("Bell", "Bell"),
    ("Alert", "Alert"),
    ("Silent", "Silent"),
];

pub const MAX_SECONDS: u64 = 30;
const MAX_BYTES: usize = 20 * 1024 * 1024;
const RATE: u32 = 44_100;

thread_local! {
    /// The sound playing now and its bus watch; replaced by the next one.
    static PLAYING: RefCell<Option<(gst::Element, gst::bus::BusWatchGuard)>> = const { RefCell::new(None) };
}

/// Initializes GStreamer once; false (and a log line) if it isn't available.
fn gst_ready() -> bool {
    match gst::init() {
        Ok(()) => true,
        Err(e) => {
            log::warn!("GStreamer unavailable, no sounds: {e}");
            false
        }
    }
}

fn stop_playing() {
    if let Some((old, _)) = PLAYING.with(|p| p.borrow_mut().take()) {
        let _ = old.set_state(gst::State::Null);
    }
}

/// Picker entries: built-in sounds, then the user's (key, label).
pub fn choices(settings: &Settings) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = BUILT_IN.iter().map(|(k, l)| (k.to_string(), tr(l).to_string())).collect();
    v.extend(settings.custom_sounds.iter().map(|c| (c.key(), c.name.clone())));
    v
}

/// Plays the sound for a settings key. Unknown keys (a removed custom sound)
/// fall back to the default chime.
pub fn play(key: &str, settings: &Settings, sounds_dir: &Path) {
    let path = if let Some(file) = key.strip_prefix("custom:") {
        let p = sounds_dir.join(file);
        if settings.custom_sounds.iter().any(|c| c.file_name == file) && p.exists() {
            Some(p)
        } else {
            built_in_file("Default")
        }
    } else {
        built_in_file(key)
    };
    let Some(path) = path else { return };
    if !gst_ready() {
        return;
    }
    let Ok(uri) = glib::filename_to_uri(&path, None) else { return };
    stop_playing();
    let playbin = match gst::ElementFactory::make("playbin").property("uri", uri.as_str()).build() {
        Ok(p) => p,
        Err(e) => {
            log::warn!("can't play sounds: {e}");
            return;
        }
    };
    playbin.set_property("volume", 0.8f64);
    // Audio only: never build a video or subtitle sink.
    playbin.set_property_from_str("flags", "audio");
    let Some(bus) = playbin.bus() else { return };
    let weak = playbin.downgrade();
    let watch = bus.add_watch_local(move |_, msg| {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(_) | MessageView::Error(_) => {
                if let MessageView::Error(e) = msg.view() {
                    log::warn!("sound playback failed: {}", e.error());
                }
                if let Some(p) = weak.upgrade() {
                    let _ = p.set_state(gst::State::Null);
                }
                glib::ControlFlow::Break
            }
            _ => glib::ControlFlow::Continue,
        }
    });
    let Ok(watch) = watch else { return };
    if let Err(e) = playbin.set_state(gst::State::Playing) {
        log::warn!("sound playback failed: {e}");
        let _ = playbin.set_state(gst::State::Null);
        return;
    }
    PLAYING.with(|p| *p.borrow_mut() = Some((playbin, watch)));
}

/// The generated WAV for a built-in sound, written once to the cache folder.
fn built_in_file(key: &str) -> Option<PathBuf> {
    if key == "Silent" {
        return None;
    }
    let key = if BUILT_IN.iter().any(|(k, _)| *k == key) { key } else { "Default" };
    let dir = glib::user_cache_dir().join("notidesk").join("sounds");
    let path = dir.join(format!("{}-v1.wav", key.to_lowercase()));
    if !path.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        if let Err(e) = std::fs::write(&path, wav(&synthesize(key))) {
            log::warn!("can't write sound {}: {e}", path.display());
            return None;
        }
    }
    Some(path)
}

/// A decaying sine note starting at `start` seconds.
fn note(buf: &mut [f32], start: f32, freq: f32, length: f32, decay: f32, gain: f32) {
    let first = (start * RATE as f32) as usize;
    let count = (length * RATE as f32) as usize;
    for i in 0..count {
        let Some(sample) = buf.get_mut(first + i) else { break };
        let t = i as f32 / RATE as f32;
        let attack = (t / 0.005).min(1.0);
        let env = attack * (-t * decay).exp();
        let wave = (TAU * freq * t).sin() + 0.25 * (TAU * 2.0 * freq * t).sin();
        *sample += gain * env * wave;
    }
}

fn synthesize(key: &str) -> Vec<f32> {
    let seconds = match key {
        "Bell" => 1.4,
        "Alert" => 0.75,
        "Pop" => 0.15,
        _ => 0.9,
    };
    let mut buf = vec![0.0f32; (seconds * RATE as f32) as usize];
    match key {
        "Ping" => note(&mut buf, 0.0, 1318.5, 0.8, 7.0, 0.5),
        "Pop" => {
            let count = buf.len();
            for (i, s) in buf.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                let freq = 720.0 - 2600.0 * t;
                let env = (1.0 - i as f32 / count as f32).powi(3);
                *s = 0.6 * env * (TAU * freq * t).sin();
            }
        }
        "Bell" => {
            note(&mut buf, 0.0, 880.0, 1.4, 3.2, 0.35);
            note(&mut buf, 0.0, 1760.0 * 1.19, 1.0, 5.0, 0.12);
        }
        "Alert" => {
            for k in 0..3 {
                note(&mut buf, k as f32 * 0.22, 1046.5, 0.16, 14.0, 0.45);
            }
        }
        // Default: a two-note chime.
        _ => {
            note(&mut buf, 0.0, 1318.5, 0.6, 6.0, 0.4);
            note(&mut buf, 0.14, 1046.5, 0.75, 5.0, 0.4);
        }
    }
    buf
}

/// 16-bit mono PCM WAV.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

/// Checks that a file is audio Notidesk can play and at most 30 seconds long,
/// then copies it into the sounds folder.
pub async fn import(file: gio::File, sounds_dir: PathBuf) -> Result<CustomSound, String> {
    let unreadable = || tr("This file isn't an audio file Notidesk can read.").to_string();
    let (bytes, _) = file.load_bytes_future().await.map_err(|_| unreadable())?;
    if bytes.is_empty() {
        return Err(unreadable());
    }
    if bytes.len() > MAX_BYTES {
        return Err(tr("The file is too large for a notification sound.").to_string());
    }

    let name = file
        .basename()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| tr("Sound").to_string());
    let ext = file
        .basename()
        .and_then(|p| p.extension().map(|s| s.to_string_lossy().to_lowercase()))
        .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "audio".into());
    let id = new_id();
    let file_name = format!("{id}.{ext}");
    let path = sounds_dir.join(&file_name);
    std::fs::create_dir_all(&sounds_dir).map_err(|e| e.to_string())?;
    std::fs::write(&path, &bytes).map_err(|e| trf("Couldn't save the file: {}", &[&e.to_string()]))?;

    // Let GStreamer read the saved copy to learn whether it's audio and how long.
    let probe = path.clone();
    let checked = gio::spawn_blocking(move || probe_audio(&probe)).await.unwrap_or(None);
    let problem = match checked {
        None => Some(unreadable()),
        Some(seconds) if seconds > MAX_SECONDS => Some(trf(
            "The sound is {} seconds long. Notification sounds can be at most 30 seconds.",
            &[&seconds.to_string()],
        )),
        Some(_) => None,
    };
    if let Some(problem) = problem {
        let _ = std::fs::remove_file(&path);
        return Err(problem);
    }
    Ok(CustomSound { id, name, file_name })
}

/// Length in whole seconds if GStreamer can decode the file and it has audio.
fn probe_audio(path: &Path) -> Option<u64> {
    if !gst_ready() {
        return None;
    }
    let uri = glib::filename_to_uri(path, None).ok()?;
    let discoverer = gst_pbutils::Discoverer::new(gst::ClockTime::from_seconds(8)).ok()?;
    let info = discoverer.discover_uri(&uri).ok()?;
    if info.audio_streams().is_empty() {
        return None;
    }
    Some(info.duration().map(|d| d.seconds()).unwrap_or(0))
}

pub fn delete(sound: &CustomSound, sounds_dir: &Path) {
    let _ = std::fs::remove_file(sounds_dir.join(&sound.file_name));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header() {
        let w = wav(&synthesize("Ping"));
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
    }
}
