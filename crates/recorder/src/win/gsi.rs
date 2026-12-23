//! Приём сообщений от CS2: свой файл в папке настроек игры и крошечный сервер на этом компе.

use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::{clock, system};
use crate::cs2::{self, Kill, Watcher};
use crate::log;

const FILE: &str = "gamestate_integration_klipin.cfg";
/// Сообщения CS2 занимают пару килобайт, больше — не она.
const MAX_BODY: usize = 256 * 1024;
const PATIENCE: Duration = Duration::from_millis(500);

/// Кладёт файл в игру и слушает её. Игра прочитает файл при следующем запуске.
/// `heard` получает время каждого её сообщения.
pub fn listen(home: &Path, heard: Arc<AtomicI64>, on_kill: impl Fn(Kill) + Send + 'static) -> io::Result<()> {
    let token = token(&home.join("cs2-token"))?;
    let config = cs2::config(&token);
    let folders = config_folders();
    if folders.is_empty() {
        log::write("CS2 не нашёл, меток по убийствам не будет");
    }
    for folder in folders {
        let path = folder.join(FILE);
        if fs::read_to_string(&path).is_ok_and(|now| now == config) {
            continue;
        }
        match fs::write(&path, &config) {
            Ok(()) => log::write(&format!("CS2 будет присылать убийства после перезапуска: {}", path.display())),
            Err(e) => log::write(&format!("файл для CS2 не записался: {}: {e}", path.display())),
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, cs2::PORT))?;
    std::thread::spawn(move || {
        let mut watcher = Watcher::new(token);
        for stream in listener.incoming().flatten() {
            let Ok(body) = receive(stream) else { continue };
            heard.store(clock::now(), Ordering::Relaxed);
            if let Some(kill) = watcher.read(&body) {
                on_kill(kill);
            }
        }
    });
    Ok(())
}

pub fn remove_config() -> Result<(), String> {
    for folder in config_folders() {
        let path = folder.join(FILE);
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

fn token(path: &Path) -> io::Result<String> {
    if let Ok(saved) = fs::read_to_string(path) {
        if saved.len() == 32 && saved.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(saved);
        }
    }
    let random = || RandomState::new().hash_one(std::process::id());
    let token = format!("{:016x}{:016x}", random(), random());
    fs::write(path, &token)?;
    Ok(token)
}

/// Папки настроек CS2 во всех библиотеках Steam, где игра установлена.
fn config_folders() -> Vec<PathBuf> {
    let Some(steam) = system::steam_folder() else { return Vec::new() };
    let list = fs::read_to_string(Path::new(&steam).join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    libraries(&list)
        .into_iter()
        .map(|library| library.join("steamapps"))
        .filter(|apps| apps.join("appmanifest_730.acf").exists())
        .map(|apps| apps.join(r"common\Counter-Strike Global Offensive\game\csgo\cfg"))
        .filter(|folder| folder.is_dir())
        .collect()
}

fn libraries(list: &str) -> Vec<PathBuf> {
    let path_of = |line: &str| {
        let value = line.trim().strip_prefix("\"path\"")?.trim();
        Some(PathBuf::from(value.trim_matches('"').replace(r"\\", r"\")))
    };
    list.lines().filter_map(path_of).collect()
}

fn receive(stream: TcpStream) -> io::Result<Vec<u8>> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut reader = BufReader::new(&stream).take(MAX_BODY as u64);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "expect" => (&stream).write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?,
            _ => {}
        }
    }
    if length > MAX_BODY {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    (&stream).write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_libraries_are_read() {
        let list = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"G:\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n}";
        assert_eq!(libraries(list), [PathBuf::from(r"G:\Steam")]);
        assert!(libraries("мусор").is_empty());
    }

    #[test]
    fn a_post_is_received_and_answered() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let game = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            stream.write_all(b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        });
        assert_eq!(receive(listener.accept().unwrap().0).unwrap(), b"hello");
        assert!(game.join().unwrap().starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn the_token_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token");
        let first = token(&path).unwrap();
        assert_eq!(first.len(), 32);
        assert_eq!(token(&path).unwrap(), first);
    }
}
