//! Клипин: всегда помнит последние минуты экрана и звука, по клавише пишет их на диск.

pub mod aac;
pub mod alerts;
pub mod bits;
pub mod clip;
pub mod cs2;
pub mod history;
pub mod log;
pub mod marks;
pub mod mp4;
pub mod nal;
pub mod settings;
pub mod sound;
pub mod spool;
pub mod win;

use std::path::{Path, PathBuf};

use settings::Settings;

/// Папка с настройками и журналом. `KLIPIN_HOME` нужен проверкам, чтобы не трогать настоящую.
pub fn home() -> PathBuf {
    let path = |name| std::env::var_os(name).map(PathBuf::from);
    path("KLIPIN_HOME").or_else(|| path("LOCALAPPDATA").map(|p| p.join("Klipin"))).unwrap_or_default()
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
