//! Команды окна. Настройки лежат в общем файле, запись перечитывает их по сигналу.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use klipin_recorder::clip::{Moment, Naming};
use klipin_recorder::settings::Settings;
use klipin_recorder::tones::TONES;
use klipin_recorder::win::autostart::{self, Autostart};
use klipin_recorder::win::keys::Key;
use klipin_recorder::win::status::{self, Status};
use klipin_recorder::win::toast::{self, Notice, Tone};
use klipin_recorder::win::{control, drafts, screens, sounds, system};
use klipin_recorder::{first_settings, home, settings_path};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{State, WebviewWindow};

use crate::dialogs;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Screen {
    width: u32,
    height: u32,
    primary: bool,
}

#[derive(Serialize)]
pub struct AutostartView {
    state: Autostart,
    /// Когда Windows запускала нас сама.
    last: Option<String>,
}

#[derive(Serialize)]
pub struct SoundView {
    /// Как записать в настройки.
    id: String,
    title: String,
    own: bool,
}

#[derive(Serialize)]
pub struct View {
    settings: Settings,
    autostart: AutostartView,
    screens: Vec<Screen>,
    sounds: Vec<SoundView>,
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
    View { settings: load(), autostart: autostart(), screens: screens.collect(), sounds: sounds() }
}

#[tauri::command]
pub fn autostart() -> AutostartView {
    let state = program().map_or(Autostart::Off, |program| autostart::state(&program));
    AutostartView { state, last: autostart::last(&home()) }
}

fn sounds() -> Vec<SoundView> {
    let ready = TONES.iter().map(|tone| SoundView { id: tone.id.into(), title: tone.title.into(), own: false });
    let own = sounds::own(&home()).into_iter().map(|id| {
        let title = id.split_once(':').map_or("", |(_, name)| name).to_string();
        SoundView { id, title, own: true }
    });
    ready.chain(own).collect()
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
    let picked = spawn_blocking(move || dialogs::pick_folder(owner, &load().folder)).await;
    picked.map_err(|e| e.to_string())?
}

/// Файл, который Windows не поняла: окно попробует расшифровать его само.
#[derive(Default)]
pub struct Foreign(Mutex<Option<PathBuf>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Added {
    Cancelled,
    Done { id: String },
    Foreign,
}

#[tauri::command]
pub async fn add_sound(window: WebviewWindow, foreign: State<'_, Foreign>) -> Reply<Added> {
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let tried = spawn_blocking(move || {
        let Some(file) = dialogs::pick_sound(owner)? else { return Ok(None) };
        let id = sounds::import(&file, &home());
        Ok::<_, String>(Some((file, id)))
    });
    Ok(match tried.await.map_err(|e| e.to_string())?? {
        None => Added::Cancelled,
        Some((_, Ok(id))) => Added::Done { id },
        Some((file, Err(_))) => {
            *foreign.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
            Added::Foreign
        }
    })
}

/// Содержимое файла, выбранного последним. Другие файлы окну не отдаём.
#[tauri::command(async)]
pub fn foreign_sound(foreign: State<Foreign>) -> Reply<Response> {
    // Окно расшифровывает файл целиком: час звука занял бы гигабайты.
    const LARGEST: u64 = 10_000_000;
    let file = foreign.0.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or("файл не выбран")?;
    if std::fs::metadata(&file).map_err(|e| e.to_string())?.len() > LARGEST {
        return Err("файл слишком большой для сигнала".into());
    }
    std::fs::read(&file).map(Response::new).map_err(|e| e.to_string())
}

/// Принимает от окна отсчёты расшифрованного файла: стерео, 48 кГц, 16 бит.
#[tauri::command]
pub fn store_sound(request: Request, foreign: State<Foreign>) -> Reply<String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("ждал звук, пришло другое".into()) };
    let file = foreign.0.lock().unwrap_or_else(PoisonError::into_inner).take().ok_or("файл не выбран")?;
    let samples: Vec<i16> = bytes.as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
    sounds::store(&sounds::name_of(&file), &samples, &home())
}

#[tauri::command]
pub fn remove_sound(id: String) -> Reply<()> {
    sounds::forget(&id, &home())
}

#[tauri::command]
pub fn play_sound(id: String, volume: u8) {
    sounds::preview(&id, volume, &home());
}

/// Показывает плашку для примера, прямо из окна.
#[tauri::command]
pub fn show_notice(right: bool) {
    let (title, detail) = ("Клип сохранён".into(), "Counter-Strike 2 · 1:04 · 187 МБ".into());
    toast::show(Notice { tone: Tone::Saved, title, detail, right });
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
    autostart::set(&program()?, on)
}

/// Снимает паузу, а если программы нет совсем, запускает её.
#[tauri::command]
pub fn turn_on() -> Reply<()> {
    if control::send("resume") { Ok(()) } else { start_program() }
}

/// Открыли окно из «Пуска» — значит, хотят, чтобы Клипин работал.
pub fn ensure_running() -> Reply<()> {
    if control::is_heard("quit") { Ok(()) } else { start_program() }
}

fn start_program() -> Reply<()> {
    let program = program()?;
    Command::new(&program).spawn().map(drop).map_err(|e| format!("{}: {e}", program.display()))
}
