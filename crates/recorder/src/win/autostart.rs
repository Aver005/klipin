//! Запуск вместе с Windows. Мало записаться в реестр: Диспетчер задач держит рядом свой список
//! запретов, и программа из него молча не стартует. Поэтому сверяем оба места.

use std::fs;
use std::path::Path;

use serde::Serialize;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};

use super::{clock, system};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("Klipin");
/// С этим словом нас запускает сама Windows: так видно, что автозапуск правда сработал.
pub const FLAG: &str = "--autostart";
const LAST: &str = "last-autostart";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Autostart {
    Off,
    On,
    /// Записаны, но Windows запретила: выключили в Диспетчере задач.
    Blocked,
    /// Записан путь, по которому программы нет.
    Lost,
}

/// Проверяет автозапуск так, как это сделает Windows при входе.
pub fn state(exe: &Path) -> Autostart {
    let Some(line) = system::read_text(RUN, NAME, RRF_RT_REG_SZ) else { return Autostart::Off };
    if line != command(exe) || !exe.exists() {
        return Autostart::Lost;
    }
    if is_blocked() {
        Autostart::Blocked
    } else {
        Autostart::On
    }
}

fn command(exe: &Path) -> String {
    format!("\"{}\" {FLAG}", exe.display())
}

/// Первый байт записи: чётный — разрешено, нечётный — запрещено. Нет записи — разрешено.
fn is_blocked() -> bool {
    let mut record = [0u8; 12];
    let mut size = record.len() as u32;
    let out = Some(record.as_mut_ptr().cast());
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, out, Some(&mut size)) };
    status.is_ok() && record[0] % 2 == 1
}

fn check(status: WIN32_ERROR) -> Result<(), String> {
    if status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        status.ok().map_err(|e| e.message())
    }
}

fn write_path(exe: &Path) -> Result<(), String> {
    let line = HSTRING::from(command(exe));
    let bytes = (line.len() as u32 + 1) * 2;
    check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), bytes) })
}

/// Программа переехала: правит путь, если автозапуск был. Выбор владельца и запрет Windows не трогает.
pub fn relocate(exe: &Path) -> Result<(), String> {
    if system::read_text(RUN, NAME, RRF_RT_REG_SZ).is_some() {
        write_path(exe)
    } else {
        Ok(())
    }
}

/// Включает или выключает автозапуск и сразу проверяет, что вышло.
pub fn set(exe: &Path, on: bool) -> Result<(), String> {
    check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME) })?;
    if !on {
        return check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) });
    }
    write_path(exe)?;
    match state(exe) {
        Autostart::On => Ok(()),
        other => Err(format!("Windows не приняла автозапуск: {other:?}")),
    }
}

/// Запоминает, что нас только что запустила Windows.
pub fn remember(home: &Path) {
    let (date, time) = clock::local_time(".", ":");
    let _ = fs::write(home.join(LAST), format!("{date} {time}"));
}

/// Когда Windows запускала нас сама: `2026.12.24 09:12:40`.
pub fn last(home: &Path) -> Option<String> {
    fs::read_to_string(home.join(LAST)).ok()
}
