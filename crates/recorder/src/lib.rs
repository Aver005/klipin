//! Клипин: всегда помнит последние минуты экрана и звука, по клавише пишет их на диск.

pub mod aac;
pub mod alerts;
pub mod bits;
pub mod clip;
pub mod cs2;
pub mod history;
pub mod log;
pub mod loud;
pub mod marks;
pub mod mp4;
pub mod nal;
pub mod settings;
pub mod sound;
pub mod spool;
pub mod tones;
pub mod win;

use std::path::{Path, PathBuf};

use settings::Settings;

/// Имя папки совпадает с тем, что знает установщик: по его галочке «удалить данные» она уйдёт целиком.
const FOLDER: &str = "ru.kiviuly.klipin";

/// Папка с настройками, звуками и журналом. `KLIPIN_HOME` нужен проверкам, чтобы не трогать настоящую.
pub fn home() -> PathBuf {
    if let Some(path) = std::env::var_os("KLIPIN_HOME") {
        return path.into();
    }
    let base = |name| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let home = base("APPDATA").join(FOLDER);
    move_in(&base("LOCALAPPDATA").join("Klipin"), &home);
    home
}

/// Первые версии держали настройки в другой папке. Забираем их один раз. Саму папку не трогаем:
/// теперь в неё ставится программа, и установщик может быть уже внутри.
fn move_in(old: &Path, new: &Path) {
    if !old.join("settings.json").exists() || new.join("settings.json").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(new);
    for name in ["cs2-token", "klipin.log", "settings.json"] {
        let _ = std::fs::rename(old.join(name), new.join(name));
    }
}

pub fn settings_path(home: &Path) -> PathBuf {
    home.join("settings.json")
}

/// Настройки первого запуска: клипы продолжаем складывать туда же, куда ShadowPlay.
pub fn first_settings() -> Settings {
    let usual = Settings::default();
    let folder = win::system::shadowplay_folder().map(PathBuf::from).unwrap_or(usual.folder.clone());
    Settings { folder, ..usual }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_move_once_and_do_not_replace_new_ones() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "1").unwrap();
        move_in(&old, &new);
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "1");
        assert!(old.is_dir() && !old.join("settings.json").exists());
        std::fs::write(old.join("settings.json"), "2").unwrap();
        move_in(&old, &new);
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "1");
    }
}
