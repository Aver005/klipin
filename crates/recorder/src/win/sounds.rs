//! Звуковые знаки: окна нет, а знать, что клип сохранён или запись сломалась, нужно сразу.
//! Владелец выбирает готовый звук или приносит свой файл, он хранится уже расшифрованным.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

use super::decode;
use crate::clip;
use crate::settings::Settings;
use crate::tones::{self, RATE};

/// Так в настройках помечен свой файл: `file:имя`.
const OWN: &str = "file:";
/// Пик звука при полной громкости: громче перекрикивало бы игру.
const FULL: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Клип уже на диске.
    Saved,
    /// Метка поставлена.
    Marked,
    /// Клип не сохранился или запись сломалась.
    Failed,
}

impl Sound {
    fn usual(self) -> &'static str {
        match self {
            Sound::Saved => "ding",
            Sound::Marked => "tick",
            Sound::Failed => "low",
        }
    }
}

#[derive(Clone)]
struct Config {
    volume: u8,
    saved: String,
    marked: String,
    failed: String,
    folder: PathBuf,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

pub fn folder(home: &Path) -> PathBuf {
    home.join("sounds")
}

pub fn configure(settings: &Settings, home: &Path) {
    let config = Config {
        volume: settings.sound_volume,
        saved: settings.saved_sound.clone(),
        marked: settings.marked_sound.clone(),
        failed: settings.failed_sound.clone(),
        folder: folder(home),
    };
    *CONFIG.lock().unwrap_or_else(PoisonError::into_inner) = Some(config);
}

/// Играет в стороне, запись не ждёт.
pub fn play(sound: Sound) {
    std::thread::spawn(move || play_now(sound));
}

/// Играет и ждёт конца.
pub fn play_now(sound: Sound) {
    let Some(config) = CONFIG.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return };
    // О поломке надо знать, даже если остальные знаки выключены.
    let volume = if sound == Sound::Failed { config.volume.max(50) } else { config.volume };
    let choice = match sound {
        Sound::Saved => &config.saved,
        Sound::Marked => &config.marked,
        Sound::Failed => &config.failed,
    };
    let samples = load(choice, &config.folder).or_else(|| load(sound.usual(), &config.folder));
    if let Some(samples) = samples.filter(|_| volume > 0) {
        emit(&samples, volume);
    }
}

/// Проигрывает звук для примера, пока владелец выбирает.
pub fn preview(choice: &str, volume: u8, home: &Path) {
    let (choice, folder) = (choice.to_string(), folder(home));
    std::thread::spawn(move || {
        if let Some(samples) = load(&choice, &folder) {
            emit(&samples, volume.max(25));
        }
    });
}

/// Стерео от -1 до 1.
fn load(choice: &str, folder: &Path) -> Option<Vec<f32>> {
    match choice.strip_prefix(OWN) {
        Some(name) => {
            let bytes = fs::read(folder.join(file_name(name))).ok()?;
            Some(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect())
        }
        None => Some(tones::find(choice)?.samples().into_iter().flat_map(|s| [s, s]).collect()),
    }
}

fn emit(samples: &[f32], volume: u8) {
    let gain = volume as f32 / 100.0 * FULL * i16::MAX as f32;
    let pcm: Vec<u8> = samples.iter().flat_map(|s| ((s * gain) as i16).to_le_bytes()).collect();
    let wav = wave(&pcm);
    let _ = unsafe { PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
}

fn wave(pcm: &[u8]) -> Vec<u8> {
    const CHANNELS: u16 = 2;
    let size = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&CHANNELS.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * CHANNELS as u32 * 2).to_le_bytes());
    wav.extend_from_slice(&(CHANNELS * 2).to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend_from_slice(pcm);
    wav
}

/// Свой звук в хранилище: просто отсчёты, без заголовка.
const KEPT: &str = ".pcm";

fn file_name(name: &str) -> String {
    let short: String = name.chars().take(60).collect();
    format!("{}{KEPT}", clip::safe_name(&short))
}

/// Свободное имя: второй «удар» из другой папки не затрёт первый. Тот же самый файл берём как есть.
fn free_name(name: &str, bytes: &[u8], folder: &Path) -> String {
    let numbered = (2..).map(|n| format!("{name} ({n})"));
    let taken = |name: &String| fs::read(folder.join(file_name(name))).is_ok_and(|kept| kept != bytes);
    std::iter::once(name.to_string()).chain(numbered).find(|name| !taken(name)).unwrap_or_default()
}

/// Принимает файл владельца и возвращает его имя для настроек.
pub fn import(file: &Path, home: &Path) -> Result<String, String> {
    store(&name_of(file), &decode::read(file)?, home)
}

/// Имя файла без папки и расширения.
pub fn name_of(file: &Path) -> String {
    file.file_stem().unwrap_or_default().to_string_lossy().trim().to_string()
}

/// Кладёт готовые отсчёты: стерео, 48 кГц, 16 бит.
pub fn store(name: &str, samples: &[i16], home: &Path) -> Result<String, String> {
    if samples.iter().all(|&s| s == 0) {
        return Err("в файле нет звука".into());
    }
    // Тихий файл поднимаем, громкий опускаем: громкость у всех звуков одна.
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(1).max(1) as f32;
    let gain = i16::MAX as f32 / peak;
    let bytes: Vec<u8> = samples.iter().flat_map(|&s| ((s as f32 * gain) as i16).to_le_bytes()).collect();
    let folder = folder(home);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let short: String = name.chars().take(50).collect();
    let stored = file_name(&free_name(&short, &bytes, &folder));
    fs::write(folder.join(&stored), bytes).map_err(|e| e.to_string())?;
    Ok(format!("{OWN}{}", stored.strip_suffix(KEPT).unwrap_or(&stored)))
}

/// Свои звуки в том виде, как они записаны в настройках.
pub fn own(home: &Path) -> Vec<String> {
    let files = fs::read_dir(folder(home)).into_iter().flatten().flatten();
    let mut names: Vec<String> =
        files.filter_map(|f| Some(format!("{OWN}{}", f.file_name().to_string_lossy().strip_suffix(KEPT)?))).collect();
    names.sort();
    names
}

pub fn forget(choice: &str, home: &Path) -> Result<(), String> {
    let name = choice.strip_prefix(OWN).ok_or("готовый звук убрать нельзя")?;
    fs::remove_file(folder(home).join(file_name(name))).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_own_sound_is_kept_evened_out_and_can_be_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let quiet: Vec<u8> = (0..9600i32).flat_map(|i| (((i % 100) * 20) as i16).to_le_bytes()).collect();
        let file = dir.path().join("мой: звук.wav".replace(':', ""));
        fs::write(&file, wave(&quiet)).unwrap();
        let choice = import(&file, dir.path()).unwrap();
        assert_eq!(choice, "file:мой звук");
        assert_eq!(own(dir.path()), std::slice::from_ref(&choice));
        let peak = load(&choice, &folder(dir.path())).unwrap().into_iter().fold(0.0f32, f32::max);
        assert!(peak > 0.99, "{peak}");
        forget(&choice, dir.path()).unwrap();
        assert!(own(dir.path()).is_empty());
        assert!(load(&choice, &folder(dir.path())).is_none());
    }

    #[test]
    fn same_names_live_side_by_side() {
        let dir = tempfile::tempdir().unwrap();
        let add = |name: &str, value: i16| store(name, &[value, -value, value, 0], dir.path()).unwrap();
        assert_eq!(add("удар", 9), "file:удар");
        assert_eq!(add("удар", 9), "file:удар");
        let other = store("удар", &[1, 0, 0, 1], dir.path()).unwrap();
        assert_eq!(other, "file:удар (2)");
        let tricky = add("клип.pcm", 9);
        assert_eq!(tricky, "file:клип.pcm");
        assert!(own(dir.path()).contains(&tricky));
        assert!(load(&tricky, &folder(dir.path())).is_some());
    }

    #[test]
    fn rubbish_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.mp3");
        fs::write(&file, "не звук").unwrap();
        assert!(import(&file, dir.path()).unwrap_err().contains("не понимаю"));
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        assert_eq!(file_name(r"..\..\settings"), "....settings.pcm");
        assert_eq!(file_name("nul"), "_nul.pcm");
    }
}
