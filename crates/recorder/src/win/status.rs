//! Состояние записи для окна и значка в трее. Лежит в общей памяти: файл пришлось бы
//! переписывать каждую секунду.

use serde::{Deserialize, Serialize};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP, FILE_MAP_READ, FILE_MAP_WRITE,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};

const NAME: PCWSTR = w!(r"Local\klipin-status");
const SIZE: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Status {
    /// Растёт с каждым обновлением: по нему видно, что запись не зависла.
    pub beat: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub source: String,
    /// Игра на экране, если она есть.
    pub game: Option<String>,
    pub held_seconds: i64,
    pub memory_mb: usize,
    /// Стоит ручная метка: клип пойдёт от неё.
    pub marked: bool,
    pub trouble: Option<String>,
}

struct View {
    mapping: HANDLE,
    at: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl View {
    fn new(mapping: HANDLE, access: FILE_MAP) -> Option<Self> {
        let at = unsafe { MapViewOfFile(mapping, access, 0, 0, SIZE) };
        if at.Value.is_null() {
            let _ = unsafe { CloseHandle(mapping) };
            return None;
        }
        Some(Self { mapping, at })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.at);
            let _ = CloseHandle(self.mapping);
        }
    }
}

/// Доска, которую пишет запись. Умерла запись — доска исчезла вместе с ней.
pub struct Board(View);

impl Board {
    pub fn create() -> Option<Self> {
        Self::named(NAME)
    }

    fn named(name: PCWSTR) -> Option<Self> {
        let mapping = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SIZE as u32, name) }.ok()?;
        View::new(mapping, FILE_MAP_WRITE).map(Self)
    }

    pub fn write(&self, status: &Status) {
        let Ok(mut text) = serde_json::to_vec(status) else { return };
        if text.len() >= SIZE {
            return;
        }
        text.resize(SIZE, 0);
        // SAFETY: доска ровно такого размера и живёт, пока жив `self`.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), self.0.at.Value.cast(), SIZE) };
    }
}

/// `None` — запись не идёт.
pub fn read() -> Option<Status> {
    read_named(NAME)
}

fn read_named(name: PCWSTR) -> Option<Status> {
    // Попали на середину записи — читаем ещё раз.
    (0..3).find_map(|_| {
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, name) }.ok()?;
        let view = View::new(mapping, FILE_MAP_READ)?;
        let mut text = vec![0u8; SIZE];
        // SAFETY: см. `write`.
        unsafe { std::ptr::copy_nonoverlapping(view.at.Value.cast(), text.as_mut_ptr(), SIZE) };
        let end = text.iter().position(|&b| b == 0)?;
        serde_json::from_slice(&text[..end]).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_and_vanishes_with_the_writer() {
        let status = Status { width: 1920, game: Some("Игра".into()), ..Default::default() };
        // Своё имя: настоящая запись может сейчас работать.
        let name = w!(r"Local\klipin-status-test");
        let board = Board::named(name).unwrap();
        board.write(&Status { trouble: Some("длинная беда".repeat(20)), ..status.clone() });
        board.write(&status);
        assert_eq!(read_named(name), Some(status));
        drop(board);
        assert_eq!(read_named(name), None);
    }
}
