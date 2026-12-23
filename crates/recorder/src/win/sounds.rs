//! Звуковые знаки: окна нет, а знать, что клип сохранён или запись сломалась, нужно сразу.

use std::sync::atomic::{AtomicU8, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

const RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    /// Нажатие принято, клип пишется.
    Saved,
    /// Метка поставлена. Короткий и тихий, чтобы не мешал в бою.
    Marked,
    Alarm,
}

/// Высота в герцах (0 — пауза) и длина в миллисекундах.
fn notes(sound: Sound) -> &'static [(f32, u32)] {
    match sound {
        Sound::Saved => &[(880.0, 70), (1318.5, 130)],
        Sound::Marked => &[(1046.5, 60)],
        Sound::Alarm => &[(330.0, 180), (0.0, 80), (330.0, 180), (0.0, 80), (247.0, 350)],
    }
}

/// Общая громкость знаков, 0–100.
static VOLUME: AtomicU8 = AtomicU8::new(50);

pub fn set_volume(volume: u8) {
    VOLUME.store(volume, Ordering::Relaxed);
}

fn loudness(sound: Sound) -> f32 {
    let volume = VOLUME.load(Ordering::Relaxed);
    // О поломке надо знать, даже если остальные знаки выключены.
    let volume = if sound == Sound::Alarm { volume.max(50) } else { volume };
    volume as f32 / 100.0 * 0.44
}

fn wave(sound: Sound) -> Vec<u8> {
    let loudness = loudness(sound);
    let mut pcm: Vec<u8> = Vec::new();
    for &(pitch, ms) in notes(sound) {
        let count = RATE * ms / 1000;
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            // Мягкие края ноты, иначе щёлкает.
            let edge = (i.min(count - i) as f32 / (RATE as f32 * 0.008)).min(1.0);
            let value = (t * pitch * std::f32::consts::TAU).sin() * edge * loudness;
            pcm.extend_from_slice(&((value * i16::MAX as f32) as i16).to_le_bytes());
        }
    }
    let size = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend(pcm);
    wav
}

/// Играет и ждёт конца.
pub fn play_now(sound: Sound) {
    if loudness(sound) == 0.0 {
        return;
    }
    let wav = wave(sound);
    let _ = unsafe { PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
}

/// Играет в стороне, запись не ждёт.
pub fn play(sound: Sound) {
    std::thread::spawn(move || play_now(sound));
}
