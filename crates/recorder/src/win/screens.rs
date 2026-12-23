//! Мониторы: какой снимаем, какого он сейчас размера и когда у него следующий кадр.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};

const PRIMARY: u32 = 1;

pub struct Screen {
    handle: isize,
    pub size: (u32, u32),
    /// Выход видеокарты: по нему ждём обновления экрана.
    pub output: IDXGIOutput,
    pub adapter: IDXGIAdapter1,
}

impl Screen {
    /// Главный монитор или монитор по номеру. Всё читается заново: игра могла сменить режим.
    pub fn find(index: Option<usize>) -> Result<Self, String> {
        let all = monitors();
        let picked = match index {
            // Выбранный монитор могли отключить: лучше писать главный, чем ничего.
            Some(i) => all.get(i).or_else(|| all.iter().find(|m| m.primary)),
            None => all.iter().find(|m| m.primary),
        };
        let m = picked.ok_or("монитор не найден")?;
        let (adapter, output) = output_of(m.handle).ok_or("у монитора нет выхода видеокарты")?;
        Ok(Self { handle: m.handle, size: m.size, output, adapter })
    }

    pub fn monitor(&self) -> HMONITOR {
        HMONITOR(self.handle as *mut _)
    }
}

/// Размеры мониторов по номерам и главный ли это.
pub fn list() -> Vec<((u32, u32), bool)> {
    monitors().into_iter().map(|m| (m.size, m.primary)).collect()
}

struct Monitor {
    handle: isize,
    size: (u32, u32),
    primary: bool,
}

pub fn monitor_rect(monitor: HMONITOR) -> Option<(RECT, bool)> {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some((info.rcMonitor, info.dwFlags & PRIMARY != 0))
}

fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> windows::core::BOOL {
        let list = &mut *(list.0 as *mut Vec<Monitor>);
        if let Some((r, primary)) = monitor_rect(m) {
            let size = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
            list.push(Monitor { handle: m.0 as isize, size, primary });
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize)) };
    list
}

fn output_of(monitor: isize) -> Option<(IDXGIAdapter1, IDXGIOutput)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..).map_while(|i| factory.EnumAdapters1(i).ok()).find_map(|adapter| {
            let output = (0..)
                .map_while(|i| adapter.EnumOutputs(i).ok())
                .find(|o| o.GetDesc().is_ok_and(|d| d.Monitor.0 as isize == monitor))?;
            Some((adapter, output))
        })
    }
}
