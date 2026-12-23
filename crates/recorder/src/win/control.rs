//! Связь между копиями программы: одна работает, остальные передают ей команду и выходят.

use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE,
};

/// Команды самой записи.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Save,
    Mark,
    /// Перечитать настройки.
    Reload,
    Stop,
}

pub const RECORD: [(&str, Command); 4] =
    [("save", Command::Save), ("mark", Command::Mark), ("reload", Command::Reload), ("stop", Command::Stop)];

/// Команды сторожа: он работает и тогда, когда запись на паузе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    Pause,
    Resume,
    Quit,
}

pub const GUARD: [(&str, Watch); 3] = [("pause", Watch::Pause), ("resume", Watch::Resume), ("quit", Watch::Quit)];

fn event_name(command: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\klipin-{command}"))
}

/// Передаёт команду работающей программе. `false` — никто не слушает.
pub fn send(command: &str) -> bool {
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name(command)) else { return false };
        let sent = SetEvent(event).is_ok();
        let _ = CloseHandle(event);
        sent
    }
}

/// Слушает ли кто-нибудь такую команду.
pub fn is_heard(command: &str) -> bool {
    match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &event_name(command)) } {
        Ok(event) => unsafe { CloseHandle(event) }.is_ok(),
        Err(_) => false,
    }
}

struct Events(Vec<HANDLE>);
// Номера событий можно ждать из любого потока.
unsafe impl Send for Events {}

pub fn listen<T: Copy + Send + Sync + 'static>(
    commands: &'static [(&'static str, T)],
    on_command: impl Fn(T) -> bool + Send + 'static,
) -> Result<()> {
    let events = commands
        .iter()
        .map(|(name, _)| unsafe { CreateEventW(None, false, false, &event_name(name)) })
        .collect::<Result<Vec<_>>>()?;
    let events = Events(events);
    std::thread::spawn(move || {
        let events = events;
        loop {
            let fired = unsafe { WaitForMultipleObjects(&events.0, false, INFINITE) };
            let Some((_, command)) = commands.get(fired.0.wrapping_sub(WAIT_OBJECT_0.0) as usize) else { return };
            if !on_command(*command) {
                return;
            }
        }
    });
    Ok(())
}

/// Место единственной работающей копии. Держится, пока жив процесс.
pub fn claim(role: &str) -> Result<bool> {
    unsafe {
        let mutex = CreateMutexW(None, true, &HSTRING::from(format!(r"Local\klipin-{role}")))?;
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        if taken {
            let _ = CloseHandle(mutex);
        }
        Ok(!taken)
    }
}
