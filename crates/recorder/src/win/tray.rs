//! Значок возле часов. Живёт у сторожа: тот работает всегда и почти ничего не весит,
//! а окно с настройками запускается отдельно и только по просьбе.

use std::cell::RefCell;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const ICON: &[u8] = include_bytes!("../../icons/tray.png");
const ICON_TROUBLE: &[u8] = include_bytes!("../../icons/tray-trouble.png");
const ICON_PAUSED: &[u8] = include_bytes!("../../icons/tray-paused.png");
const CLICK: u32 = WM_APP + 1;
const CLOSE: u32 = WM_APP + 2;
const TIMER: usize = 1;
const LOOK_MS: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Fine,
    Starting,
    Paused,
    Trouble,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub mood: Mood,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Mark,
    Folder,
    Settings,
    Pause,
    Resume,
    Quit,
}

const CHOICES: [Choice; 7] =
    [Choice::Save, Choice::Mark, Choice::Folder, Choice::Settings, Choice::Pause, Choice::Resume, Choice::Quit];

pub trait Owner {
    fn face(&self) -> Face;
    fn choose(&self, choice: Choice);
}

struct Tray {
    owner: Box<dyn Owner>,
    icons: [HICON; 3],
    shown: Option<Face>,
    taskbar_created: u32,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

/// Окно значка, чтобы закрыть его из другого потока.
#[derive(Clone, Copy)]
pub struct Closer(isize);

impl Closer {
    pub fn close(self) {
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// Показывает значок и живёт, пока его не закроют. `ready` получает ручку для закрытия.
pub fn run(owner: Box<dyn Owner>, ready: impl FnOnce(Closer)) -> windows::core::Result<()> {
    let icons = [icon(ICON)?, icon(ICON_PAUSED)?, icon(ICON_TROUBLE)?];
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    TRAY.set(Some(Tray { owner, icons, shown: None, taskbar_created }));
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: w!("KlipinTray"), ..Default::default() };
        RegisterClassW(&class);
        // Обычное скрытое окно: о перезапуске Проводника служебным окнам не сообщают.
        let (style, extra) = (WINDOW_STYLE(0), WS_EX_TOOLWINDOW);
        let window = CreateWindowExW(extra, w!("KlipinTray"), w!("Klipin"), style, 0, 0, 0, 0, None, None, None, None)?;
        ready(Closer(window.0 as isize));
        refresh(window, true);
        SetTimer(Some(window), TIMER, LOOK_MS, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn icon(png: &[u8]) -> windows::core::Result<HICON> {
    const VERSION: u32 = 0x0003_0000;
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    unsafe { CreateIconFromResourceEx(png, true, VERSION, size, size, LR_DEFAULTCOLOR) }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

/// Обновляет значок и подсказку, если что-то изменилось. `again` — значка ещё нет.
fn refresh(window: HWND, again: bool) {
    TRAY.with_borrow_mut(|tray| {
        let Some(tray) = tray else { return };
        let face = tray.owner.face();
        if !again && tray.shown.as_ref() == Some(&face) {
            return;
        }
        let mut data = data(window);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CLICK;
        data.hIcon = tray.icons[match face.mood {
            Mood::Fine => 0,
            Mood::Paused | Mood::Starting => 1,
            Mood::Trouble => 2,
        }];
        let limit = data.szTip.len() - 1;
        for (place, letter) in data.szTip.iter_mut().zip(face.text.encode_utf16().take(limit)) {
            *place = letter;
        }
        let shown = unsafe { Shell_NotifyIconW(if again { NIM_ADD } else { NIM_MODIFY }, &data) }.as_bool();
        // Панель задач при входе в Windows бывает не готова: попробуем через секунду.
        tray.shown = shown.then_some(face);
        if !shown && !again {
            let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
        }
    });
}

extern "system" fn on_message(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    let taskbar_created = TRAY.with_borrow(|t| t.as_ref().map(|t| t.taskbar_created));
    match message {
        CLICK => match long.0 as u32 {
            WM_LBUTTONUP => choose(Choice::Settings),
            WM_RBUTTONUP => {
                if let Some(choice) = ask(window) {
                    choose(choice);
                }
            }
            _ => {}
        },
        WM_TIMER => refresh(window, false),
        CLOSE => unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(window));
            PostQuitMessage(0);
        },
        _ if Some(message) == taskbar_created => refresh(window, true),
        _ => return unsafe { DefWindowProcW(window, message, wide, long) },
    }
    LRESULT(0)
}

fn choose(choice: Choice) {
    TRAY.with_borrow(|tray| {
        if let Some(tray) = tray {
            tray.owner.choose(choice);
        }
    });
}

fn ask(window: HWND) -> Option<Choice> {
    let face = TRAY.with_borrow(|t| t.as_ref().map(|t| t.owner.face()))?;
    let paused = face.mood == Mood::Paused;
    let title = |choice| match choice {
        Choice::Save => "Сохранить клип",
        Choice::Mark => "Поставить метку",
        Choice::Folder => "Открыть клипы",
        Choice::Settings => "Настройки",
        Choice::Pause => "Приостановить запись",
        Choice::Resume => "Продолжить запись",
        Choice::Quit => "Выйти",
    };
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let line = |text: &str, id: usize, off: bool| {
            let flags = if off { MF_STRING | MF_GRAYED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
        };
        let split = || drop(AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()));
        let item = |choice: Choice, off: bool| {
            let id = CHOICES.iter().position(|c| *c == choice).map_or(0, |i| i + 1);
            line(title(choice), id, off);
        };
        line(&face.text, 0, true);
        split();
        let silent = paused || face.mood == Mood::Starting;
        item(Choice::Save, silent);
        item(Choice::Mark, silent);
        split();
        item(Choice::Folder, false);
        item(Choice::Settings, false);
        split();
        item(if paused { Choice::Resume } else { Choice::Pause }, false);
        item(Choice::Quit, false);

        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Без этого меню не закроется, если щёлкнуть мимо.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = DestroyMenu(menu);
        CHOICES.get((picked.0 as usize).checked_sub(1)?).copied()
    }
}
