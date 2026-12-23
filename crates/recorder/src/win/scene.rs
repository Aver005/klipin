//! Что сейчас на экране: игра или рабочий стол. От этого зависят частота кадров и имя папки.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId};

use super::{clock, processes, screens};
use crate::history::SECOND;

const LOOK: Duration = Duration::from_millis(500);
/// После выхода из игры ещё держим её частоту: свернул на минуту — клип не рваный.
const LINGER: i64 = 120 * SECOND;
/// Папки, куда магазины ставят игры. Так узнаём игру в окне.
const GAME_FOLDERS: [&str; 5] = [r"\steamapps\common\", r"\epic games\", r"\riot games\", r"\gog games\", r"\xboxgames\"];

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub title: String,
    pub last_seen: i64,
}

#[derive(Clone, Default)]
pub struct Scene {
    game: Arc<Mutex<Option<Game>>>,
}

pub struct Rules {
    pub games: Vec<String>,
    pub not_games: Vec<String>,
}

impl Rules {
    fn is_game(&self, path: &str, fullscreen: bool) -> bool {
        let path = path.to_lowercase();
        let exe = path.rsplit('\\').next().unwrap_or_default();
        let listed = |list: &[String]| list.iter().any(|name| name.to_lowercase() == exe);
        if listed(&self.not_games) {
            return false;
        }
        listed(&self.games) || fullscreen || GAME_FOLDERS.iter().any(|folder| path.contains(folder))
    }
}

impl Scene {
    /// Следит за окном на переднем плане, пока программа жива.
    pub fn watch(rules: Rules) -> Self {
        let scene = Self::default();
        let shared = scene.clone();
        std::thread::spawn(move || loop {
            if let Some(title) = game_in_front(&rules) {
                shared.set(Game { title, last_seen: clock::now() });
            }
            std::thread::sleep(LOOK);
        });
        scene
    }

    fn set(&self, game: Game) {
        *self.game.lock().unwrap_or_else(|e| e.into_inner()) = Some(game);
    }

    fn last_game(&self) -> Option<Game> {
        self.game.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_playing(&self) -> bool {
        self.last_game().is_some_and(|g| clock::now() - g.last_seen < LINGER)
    }

    /// Игра, которая сейчас на переднем плане.
    pub fn current(&self) -> Option<String> {
        self.game_since(clock::now() - 2 * SECOND)
    }

    /// Игра, которая была на экране не раньше `from`.
    pub fn game_since(&self, from: i64) -> Option<String> {
        self.last_game().filter(|g| g.last_seen >= from).map(|g| g.title)
    }
}

fn game_in_front(rules: &Rules) -> Option<String> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    let path = processes::path_of(pid)?;
    rules.is_game(&path, covers_screen(window)).then(|| title_of(window, &path))
}

fn covers_screen(window: HWND) -> bool {
    let mut rect = RECT::default();
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let Some((screen, _)) = screens::monitor_rect(monitor) else { return false };
    unsafe { GetWindowRect(window, &mut rect) }.is_ok()
        && rect.left <= screen.left
        && rect.top <= screen.top
        && rect.right >= screen.right
        && rect.bottom >= screen.bottom
}

fn title_of(window: HWND, path: &str) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, &mut buffer) }.max(0) as usize;
    let title = String::from_utf16_lossy(&buffer[..length]);
    if title.trim().is_empty() {
        let exe = path.rsplit('\\').next().unwrap_or_default();
        return exe.trim_end_matches(".exe").to_string();
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_are_told_from_programs() {
        let rules = Rules { games: vec!["javaw.exe".into()], not_games: vec!["chrome.exe".into()] };
        assert!(rules.is_game(r"G:\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe", false));
        assert!(rules.is_game(r"C:\Java\bin\javaw.exe", false));
        assert!(rules.is_game(r"D:\Other\game.exe", true));
        assert!(!rules.is_game(r"D:\Other\editor.exe", false));
        assert!(!rules.is_game(r"C:\Program Files\Google\Chrome\chrome.exe", true));
    }
}
