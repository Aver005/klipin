//! Команды окна. Настройки лежат в общем файле, запись перечитывает их по сигналу.

use std::path::PathBuf;
use std::process::Command;

use klipin_recorder::clip::{Moment, Naming};
use klipin_recorder::settings::Settings;
use klipin_recorder::win::keys::Key;
use klipin_recorder::win::status::{self, Status};
use klipin_recorder::win::{control, drafts, screens, system};
use klipin_recorder::{first_settings, home, settings_path};
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

use crate::folder_dialog;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Screen {
    width: u32,
    height: u32,
    primary: bool,
}

#[derive(Serialize)]
pub struct View {
    settings: Settings,
    autostart: bool,
    screens: Vec<Screen>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    Clips,
    Drafts,
    Log,
}

fn load() -> Settings {
    Settings::load(&settings_path(&home()), first_settings)
}

#[tauri::command]
pub fn view() -> View {
    let screens = screens::list().into_iter().map(|((width, height), primary)| Screen { width, height, primary });
    View { settings: load(), autostart: system::has_autostart(), screens: screens.collect() }
}

#[tauri::command]
pub fn status() -> Option<Status> {
    status::read()
}

/// Сохраняет настройки и возвращает их такими, какими они легли на диск.
#[tauri::command]
pub fn save(settings: Settings) -> Reply<Settings> {
    let (save, mark) = (Key::parse(&settings.save_key)?, Key::parse(&settings.mark_key)?);
    if save == mark {
        return Err("одна клавиша не может делать два дела".into());
    }
    let settings = settings.sane();
    settings.save(&settings_path(&home())).map_err(|e| format!("настройки не записались: {e}"))?;
    control::send("reload");
    Ok(settings)
}

/// Как будет называться клип с такими настройками.
#[tauri::command]
pub fn example(settings: Settings) -> PathBuf {
    let settings = settings.sane();
    let at = Moment { date: "2026.12.24".into(), time: "21.45.08".into() };
    let naming = Naming { folder: settings.folder, split_by_game: settings.split_by_game, template: settings.name_template };
    naming.path("Counter-Strike 2", &at, None)
}

#[tauri::command]
pub async fn choose_folder(window: WebviewWindow) -> Reply<Option<PathBuf>> {
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let picked = tauri::async_runtime::spawn_blocking(move || folder_dialog::pick(owner, &load().folder)).await;
    picked.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn open_place(place: Place) -> Reply<()> {
    let folder = load().folder;
    match place {
        Place::Clips => system::open_folder(&folder),
        Place::Drafts => system::open_folder(&drafts::folder(&folder)),
        Place::Log => system::open_folder(&home()),
    }
}

/// Сама программа лежит рядом с окном.
fn program() -> Reply<PathBuf> {
    Ok(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("klipin.exe"))
}

#[tauri::command]
pub fn set_autostart(on: bool) -> Reply<()> {
    let program = program()?;
    system::set_autostart(on.then_some(program.as_path()))
}

/// Снимает паузу, а если программы нет совсем, запускает её.
#[tauri::command]
pub fn turn_on() -> Reply<()> {
    if control::send("resume") {
        return Ok(());
    }
    let program = program()?;
    Command::new(&program).spawn().map(drop).map_err(|e| format!("{}: {e}", program.display()))
}
