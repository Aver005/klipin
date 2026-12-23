//! Журнал в файле: у программы нет окна, а узнать, что с ней было ночью, нужно.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

const MAX_BYTES: u64 = 2_000_000;

static FILE: Mutex<Option<File>> = Mutex::new(None);

/// Открывает журнал. Разросшийся уходит в `.old`, прошлый `.old` пропадает.
pub fn open(path: &Path) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        fs::rename(path, path.with_extension("old"))?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    Ok(())
}

pub fn write(text: &str) {
    let (date, time) = crate::win::clock::local_time("-", ":");
    let line = format!("{date} {time} {text}\n");
    match FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        Some(file) => {
            let _ = file.write_all(line.as_bytes());
        }
        None => eprint!("{line}"),
    }
}
