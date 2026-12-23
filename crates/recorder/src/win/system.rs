//! Мелочи Windows: автозапуск, папка ShadowPlay, приоритет и отсутствие хозяина.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, TerminateProcess, ABOVE_NORMAL_PRIORITY_CLASS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("Klipin");
const SHADOWPLAY: PCWSTR = w!(r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS");

fn check(status: WIN32_ERROR) -> Result<(), String> {
    status.ok().map_err(|e| e.message())
}

/// Запускать `exe` вместе с Windows. `None` — больше не запускать.
pub fn set_autostart(exe: Option<&Path>) -> Result<(), String> {
    let Some(exe) = exe else {
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) };
        return if status == ERROR_FILE_NOT_FOUND { Ok(()) } else { check(status) };
    };
    let line = HSTRING::from(format!("\"{}\"", exe.display()));
    let bytes = (line.len() as u32 + 1) * 2;
    check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), bytes) })
}

pub fn has_autostart() -> bool {
    read_text(RUN, NAME, RRF_RT_REG_SZ).is_some()
}

/// Куда складывал клипы ShadowPlay: при первом запуске продолжаем там же.
pub fn shadowplay_folder() -> Option<String> {
    read_text(SHADOWPLAY, w!("DefaultPathW"), RRF_RT_REG_BINARY)
}

pub fn steam_folder() -> Option<String> {
    read_text(w!(r"Software\Valve\Steam"), w!("SteamPath"), RRF_RT_REG_SZ)
}

/// Показывает папку в Проводнике. Нет её — создаёт: до первого клипа папка может не существовать.
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| format!("{}: {e}", folder.display());
    std::fs::create_dir_all(folder).map_err(text)?;
    std::process::Command::new("explorer").arg(folder).spawn().map(drop).map_err(text)
}

/// Убирает файл в корзину: удалённое по ошибке можно вернуть.
pub fn recycle(path: &Path) -> Result<(), String> {
    let list: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(list.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    match unsafe { SHFileOperationW(&mut operation) } {
        0 if !operation.fAnyOperationsAborted.as_bool() => Ok(()),
        code => Err(format!("корзина не приняла, код {code}")),
    }
}

fn read_text(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<String> {
    let mut buffer = [0u16; 520];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let out = Some(buffer.as_mut_ptr().cast());
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, out, Some(&mut bytes)) };
    check(status).ok()?;
    let end = buffer.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end])).filter(|path| !path.is_empty())
}

/// Выйти немедленно. Обычный выход ждёт библиотеку драйвера, а она могла и зависнуть.
pub fn die(code: u32) -> ! {
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::abort()
}

/// Чуть выше игры: наших дел мало, но ждать очереди к процессору они не могут.
pub fn raise_priority() {
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
}

/// За компом кто-то есть: мышь или клавиатуру трогали в последнюю минуту.
pub fn somebody_here() -> bool {
    const AWAY_MS: u32 = 60_000;
    idle_ms() < AWAY_MS
}

fn idle_ms() -> u32 {
    let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetLastInputInfo(&mut last).as_bool() {
            GetTickCount().wrapping_sub(last.dwTime)
        } else {
            0
        }
    }
}
