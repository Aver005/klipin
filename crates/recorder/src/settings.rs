//! Настройки в JSON. Битый файл откладываем в сторону и живём на умолчаниях: запись важнее.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clip;
use crate::log;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Куда складывать клипы.
    pub folder: PathBuf,
    /// Папка на каждую игру или всё вместе.
    pub split_by_game: bool,
    /// Имя клипа, `{игра}`, `{дата}` и `{время}` подставляются.
    pub name_template: String,
    /// Обычный клип.
    pub clip_seconds: u32,
    /// До такой длины его раздвигают убийства. Ручные метки предела не знают.
    pub longest_clip_seconds: u32,
    /// Запас перед меткой.
    pub lead_seconds: u32,
    pub memory_seconds: u32,
    pub max_memory_mb: u32,
    /// Громкость сигналов, 0–100. Сигнал о поломке слышен всегда.
    pub sound_volume: u8,
    /// Готовый звук или свой: `file:имя`.
    pub saved_sound: String,
    pub marked_sound: String,
    pub failed_sound: String,
    /// Плашка поверх игры.
    pub notices: bool,
    pub notices_right: bool,
    /// Новый клип не повторяет прошлый: начинается не раньше его конца.
    pub continue_last: bool,
    pub save_key: String,
    pub mark_key: String,
    /// Через столько минут метка без сохранения уходит в черновики.
    pub forget_minutes: u32,
    pub draft_days: u32,
    /// Узнавать об убийствах от CS2.
    pub cs2_kills: bool,
    /// Метки по громкости: 0 — нет, 1 — реже, 2 — обычно, 3 — чаще.
    pub loud_marks: u8,
    /// Столько убийств за раунд попадает в черновики само.
    pub draft_kills: usize,
    pub game_fps: u32,
    pub desktop_fps: u32,
    /// Меньше число — лучше картинка и больше файл. 23 на глаз не отличить от оригинала.
    pub quality: u8,
    /// Номер монитора, `null` — главный.
    pub screen: Option<usize>,
    /// Брать кадр из драйвера NVIDIA. `false` — сразу запасной захват Windows.
    pub driver_capture: bool,
    /// Программа, чей звук идёт отдельной дорожкой.
    pub voice_app: String,
    /// Всегда считать игрой, даже в окне.
    pub games: Vec<String>,
    /// Никогда не считать игрой, даже на весь экран.
    pub not_games: Vec<String>,
}

const NOT_GAMES: [&str; 14] = [
    "explorer.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "browser.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "obs64.exe",
    "discord.exe",
    "telegram.exe",
    "LockApp.exe",
    "ShareX.exe",
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Videos"),
            split_by_game: true,
            name_template: clip::USUAL_NAME.into(),
            clip_seconds: 45,
            longest_clip_seconds: 90,
            lead_seconds: 12,
            memory_seconds: 300,
            max_memory_mb: 3000,
            sound_volume: 50,
            saved_sound: "ding".into(),
            marked_sound: "tick".into(),
            failed_sound: "low".into(),
            notices: true,
            notices_right: false,
            continue_last: true,
            save_key: "Numpad5".into(),
            mark_key: "Numpad4".into(),
            forget_minutes: 30,
            draft_days: 7,
            cs2_kills: true,
            loud_marks: 2,
            draft_kills: 4,
            game_fps: 60,
            desktop_fps: 30,
            quality: 23,
            screen: None,
            driver_capture: true,
            voice_app: "Discord.exe".into(),
            games: vec!["javaw.exe".into()],
            not_games: NOT_GAMES.map(String::from).to_vec(),
        }
    }
}

impl Settings {
    /// Читает настройки, а при первом запуске создаёт их со значениями из `first`.
    pub fn load(path: &Path, first: impl FnOnce() -> Settings) -> Settings {
        let settings = match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::write(&format!("настройки не читаются, беру обычные: {e}"));
                let _ = fs::rename(path, path.with_extension("broken"));
                first()
            }),
            Err(_) => first(),
        }
        .sane();
        if !path.exists() {
            if let Err(e) = settings.save(path) {
                log::write(&format!("настройки не сохранились: {e}"));
            }
        }
        settings
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let draft = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&draft, serde_json::to_vec_pretty(self)?)?;
        fs::rename(draft, path)
    }

    /// Эти настройки меняются только с перезапуском записи: память при этом забывается.
    pub fn needs_restart(&self, new: &Settings) -> bool {
        let core = |s: &Settings| {
            (
                (s.screen, s.driver_capture, s.game_fps, s.quality, s.memory_seconds, s.max_memory_mb),
                (s.voice_app.clone(), s.games.clone(), s.not_games.clone(), s.cs2_kills),
            )
        };
        core(self) != core(new)
    }

    /// Опечатка в файле не должна оставить без записи.
    pub fn sane(mut self) -> Self {
        if self.name_template.trim().is_empty() {
            self.name_template = clip::USUAL_NAME.into();
        }
        self.sound_volume = self.sound_volume.min(100);
        self.game_fps = self.game_fps.clamp(24, 240);
        self.desktop_fps = self.desktop_fps.clamp(5, self.game_fps);
        self.quality = self.quality.clamp(15, 40);
        self.clip_seconds = self.clip_seconds.clamp(5, 3600);
        self.longest_clip_seconds = self.longest_clip_seconds.clamp(self.clip_seconds, 3600);
        self.lead_seconds = self.lead_seconds.min(120);
        self.memory_seconds = self.memory_seconds.clamp(self.longest_clip_seconds, 7200);
        self.forget_minutes = self.forget_minutes.clamp(1, 240);
        self.draft_days = self.draft_days.max(1);
        self.draft_kills = self.draft_kills.max(2);
        self.loud_marks = self.loud_marks.min(3);
        self.max_memory_mb = self.max_memory_mb.clamp(200, 16_000);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_writes_the_file_and_later_runs_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let first = Settings { clip_seconds: 30, ..Default::default() };
        assert_eq!(Settings::load(&path, || first.clone()), first);
        assert_eq!(Settings::load(&path, Settings::default), first);
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ не json").unwrap();
        assert_eq!(Settings::load(&path, Settings::default), Settings::default());
        assert!(path.with_extension("broken").exists());
    }

    #[test]
    fn only_the_core_needs_a_restart() {
        let old = Settings::default();
        let folder = Settings { folder: "D:/Клипы".into(), clip_seconds: 60, save_key: "F8".into(), ..old.clone() };
        assert!(!old.needs_restart(&folder));
        assert!(old.needs_restart(&Settings { quality: 20, ..old.clone() }));
    }

    #[test]
    fn missing_and_wild_values_are_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{ "gameFps": 0, "clipSeconds": 600, "memorySeconds": 5 }"#).unwrap();
        let s = Settings::load(&path, Settings::default);
        assert_eq!((s.game_fps, s.memory_seconds), (24, 600));
        assert_eq!(s.save_key, "Numpad5");
    }
}
