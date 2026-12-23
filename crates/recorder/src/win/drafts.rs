//! Черновики: моменты, которые владелец не сохранил сам. Старые уходят в корзину.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use super::system;
use crate::log;

const FOLDER: &str = "Черновики";
/// Дата и время в имени клипа, цифры заменены нулями.
const TIME_SHAPE: &str = " 0000.00.00 - 00.00.00";
const LOOK: Duration = Duration::from_secs(3600);

pub fn folder(clips: &Path) -> PathBuf {
    clips.join(FOLDER)
}

/// Где и сколько хранить черновики. Настройки могут смениться на ходу.
#[derive(Clone)]
pub struct Shelf(Arc<Mutex<(Vec<PathBuf>, u32)>>);

impl Shelf {
    /// Раз в час убирает из этих папок черновики старше `days` дней.
    pub fn keep_tidy(folders: Vec<PathBuf>, days: u32) -> Self {
        let shelf = Self(Arc::new(Mutex::new((folders, days))));
        let shared = shelf.clone();
        std::thread::spawn(move || loop {
            shared.tidy();
            std::thread::sleep(LOOK);
        });
        shelf
    }

    pub fn change(&self, folders: Vec<PathBuf>, days: u32) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = (folders, days);
    }

    fn tidy(&self) {
        let (folders, days) = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let age = Duration::from_secs(days as u64 * 24 * 3600);
        for path in folders.iter().flat_map(|folder| expired(folder, SystemTime::now(), age)) {
            match system::recycle(&path) {
                Ok(()) => log::write(&format!("старый черновик ушёл в корзину: {}", path.display())),
                Err(e) => log::write(&format!("черновик не убрался: {}: {e}", path.display())),
            }
        }
    }
}

/// Только ролики в папках игр: чужое, что положили рядом, не трогаем.
fn expired(folder: &Path, now: SystemTime, age: Duration) -> Vec<PathBuf> {
    let inside = |path: &Path| fs::read_dir(path).into_iter().flatten().flatten();
    inside(folder)
        .filter(|entry| entry.path().is_dir())
        .flat_map(|game| {
            let name = game.file_name();
            inside(&game.path()).filter(move |file| is_ours(&file.path(), &name.to_string_lossy())).collect::<Vec<_>>()
        })
        .filter(|file| {
            let changed = file.metadata().and_then(|m| m.modified()).ok();
            changed.and_then(|time| now.duration_since(time).ok()).is_some_and(|passed| passed > age)
        })
        .map(|file| file.path())
        .collect()
}

/// Имя ровно такое, как даёт сам Клипин. Дописал хоть слово — значит, дорожишь.
fn is_ours(path: &Path, game: &str) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let time = name.strip_prefix(game).unwrap_or_default();
    let shape: String = time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    let (stamp, number) = shape.split_at_checked(TIME_SHAPE.len()).unwrap_or_default();
    path.extension().is_some_and(|e| e == "mp4") && stamp == TIME_SHAPE && ["", " (0)", " (00)"].contains(&number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_old_clips_expire() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Counter-Strike 2");
        fs::create_dir_all(&game).unwrap();
        let ours = game.join("Counter-Strike 2 2026.12.24 - 01.22.33.mp4");
        let named = game.join("Counter-Strike 2 2026.12.24 - 01.22.33 эйс.mp4");
        for name in [ours.as_path(), &named, &game.join("мой эйс.mp4"), &game.join("notes.txt"), &dir.path().join("x.mp4")]
        {
            fs::write(name, "").unwrap();
        }
        let week = Duration::from_secs(7 * 24 * 3600);
        assert!(expired(dir.path(), SystemTime::now(), week).is_empty());
        let later = SystemTime::now() + week + LOOK;
        assert_eq!(expired(dir.path(), later, week), [ours]);
        assert!(expired(&dir.path().join("нет такой"), later, week).is_empty());
    }
}
