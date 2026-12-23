//! Размеры экрана в настоящих пикселях: иначе при масштабе 125% Windows отдаёт 2048x1152
//! вместо 2560x1440, и запись выходит мыльной.

use windows::core::Result;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

pub fn use_real_pixels() -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
}
