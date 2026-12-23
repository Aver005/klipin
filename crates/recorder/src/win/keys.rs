//! Клавиши «сохранить» и «метка». Слушаем ввод рядом с игрой, а не вместо неё: они по-прежнему
//! печатают и работают в игре. Сверяем по месту на клавиатуре, поэтому NumLock не мешает.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT,
    RIM_TYPEKEYBOARD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_KEY_E0,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WNDCLASSW,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    modifiers: Vec<VIRTUAL_KEY>,
    scan: u16,
    extended: bool,
}

/// Цифры на Numpad по месту на клавиатуре, от нуля до девяти.
const NUMPAD: [u16; 10] = [0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49];

/// Остальные клавиши: имя, место и пометка «дополнительная». Имена как в браузере.
const NAMED: [(&str, u16, bool); 30] = [
    ("insert", 0x52, true),
    ("delete", 0x53, true),
    ("home", 0x47, true),
    ("end", 0x4f, true),
    ("pageup", 0x49, true),
    ("pagedown", 0x51, true),
    ("arrowup", 0x48, true),
    ("arrowdown", 0x50, true),
    ("arrowleft", 0x4b, true),
    ("arrowright", 0x4d, true),
    ("numpadadd", 0x4e, false),
    ("numpadsubtract", 0x4a, false),
    ("numpadmultiply", 0x37, false),
    ("numpaddivide", 0x35, true),
    ("numpaddecimal", 0x53, false),
    ("numpadenter", 0x1c, true),
    ("backquote", 0x29, false),
    ("minus", 0x0c, false),
    ("equal", 0x0d, false),
    ("bracketleft", 0x1a, false),
    ("bracketright", 0x1b, false),
    ("backslash", 0x2b, false),
    ("semicolon", 0x27, false),
    ("quote", 0x28, false),
    ("comma", 0x33, false),
    ("period", 0x34, false),
    ("slash", 0x35, false),
    ("space", 0x39, false),
    ("scrolllock", 0x46, false),
    ("capslock", 0x3a, false),
];

impl Key {
    /// `Numpad5`, `F8`, `Ctrl+Shift+S`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut modifiers = Vec::new();
        let mut place = None;
        for part in text.split('+').map(|p| p.trim().to_lowercase()) {
            match part.as_str() {
                "ctrl" => modifiers.push(VK_CONTROL),
                "alt" => modifiers.push(VK_MENU),
                "shift" => modifiers.push(VK_SHIFT),
                key => place = Some(place_of(key).ok_or_else(|| format!("не знаю клавишу «{part}»"))?),
            }
        }
        let (scan, extended) = place.ok_or_else(|| format!("в «{text}» нет клавиши"))?;
        Ok(Self { modifiers, scan, extended })
    }

    fn held_modifiers(&self) -> bool {
        self.modifiers.iter().all(|key| unsafe { GetAsyncKeyState(key.0 as i32) } < 0)
    }
}

fn place_of(key: &str) -> Option<(u16, bool)> {
    if let Some(digit) = key.strip_prefix("numpad").and_then(|digit| digit.parse::<usize>().ok()) {
        return NUMPAD.get(digit).map(|&scan| (scan, false));
    }
    if let Some(&(_, scan, extended)) = NAMED.iter().find(|(name, ..)| *name == key) {
        return Some((scan, extended));
    }
    let mut letters = key.chars();
    let virtual_key = match (letters.next()?, letters.as_str()) {
        (c, "") if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u32,
        ('f', number) => 0x6f + number.parse::<u32>().ok().filter(|n| (1..=24).contains(n))?,
        _ => return None,
    };
    let scan = unsafe { MapVirtualKeyW(virtual_key, MAPVK_VK_TO_VSC) };
    (scan != 0).then_some((scan as u16, false))
}

struct Button {
    key: Key,
    down: AtomicBool,
    pressed: Action,
}

pub type Action = Box<dyn Fn() + Send + Sync>;

static BUTTONS: Mutex<Vec<Button>> = Mutex::new(Vec::new());

/// Меняет клавиши на ходу. Зовёт действие на каждое нажатие, удержание считается одним.
pub fn set(keys: Vec<(Key, Action)>) {
    let buttons = keys.into_iter().map(|(key, pressed)| Button { key, down: AtomicBool::new(false), pressed }).collect();
    *BUTTONS.lock().unwrap_or_else(|e| e.into_inner()) = buttons;
}

/// Начинает слушать клавиатуру.
pub fn listen() -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ready = open_window().map_err(|e| e.message());
        let ok = ready.is_ok();
        let _ = tx.send(ready);
        let mut message = MSG::default();
        while ok && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&message) };
        }
    });
    rx.recv().map_err(|e| e.to_string())?
}

fn open_window() -> windows::core::Result<()> {
    const KEYBOARD: RAWINPUTDEVICE =
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: HWND(std::ptr::null_mut()) };
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: w!("KlipinKeys"), ..Default::default() };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("KlipinKeys"),
            w!("Klipin"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?;
        let device = RAWINPUTDEVICE { hwndTarget: window, ..KEYBOARD };
        RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
    }
}

extern "system" fn on_message(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    if message == WM_INPUT {
        on_input(HRAWINPUT(long.0 as *mut _));
    }
    unsafe { DefWindowProcW(window, message, wide, long) }
}

fn on_input(handle: HRAWINPUT) {
    let mut input = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let read = unsafe { GetRawInputData(handle, RID_INPUT, Some((&raw mut input).cast()), &mut size, header) };
    if read == u32::MAX || input.header.dwType != RIM_TYPEKEYBOARD.0 {
        return;
    }
    // SAFETY: тип проверен строкой выше.
    let keyboard = unsafe { input.data.keyboard };
    let flags = keyboard.Flags as u32;
    let place = (keyboard.MakeCode, flags & RI_KEY_E0 != 0);
    let down = flags & RI_KEY_BREAK == 0;
    let buttons = BUTTONS.lock().unwrap_or_else(|e| e.into_inner());
    for button in buttons.iter().filter(|b| (b.key.scan, b.key.extended) == place) {
        let was_down = button.down.swap(down, Ordering::Relaxed);
        if down && !was_down && button.key.held_modifiers() {
            (button.pressed)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_by_place() {
        let numpad = Key::parse("Numpad5").unwrap();
        assert_eq!((numpad.scan, numpad.extended), (0x4c, false));
        assert_eq!(Key::parse("F8").unwrap().scan, 0x42);
        assert!(Key::parse("Insert").unwrap().extended);
        assert_eq!(Key::parse("NumpadAdd").unwrap().scan, 0x4e);
        assert_eq!(Key::parse("Ctrl + Shift + s").unwrap().modifiers, [VK_CONTROL, VK_SHIFT]);
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(Key::parse("Numpad12").is_err());
        assert!(Key::parse("Ctrl").unwrap_err().contains("нет клавиши"));
        assert!(Key::parse("пробел").is_err());
    }
}
