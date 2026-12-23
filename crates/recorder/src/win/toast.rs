//! Плашка поверх игры: клип сохранён, метка стоит, что-то сломалось. Не берёт фокус и мышь.
//! Прятать её от съёмки нельзя: окно с таким запретом ослепило бы захват из драйвера.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, MonitorFromWindow, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

use super::screens;
use crate::log;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Saved,
    Marked,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub tone: Tone,
    pub title: String,
    pub detail: String,
    /// С правого края экрана, а не с левого.
    pub right: bool,
}

const FRAME: Duration = Duration::from_millis(12);
const APPEAR: f32 = 0.18;
const LEAVE: f32 = 0.22;
// Размеры в точках, на экране умножаются на масштаб Windows.
const TOP: f32 = 100.0;
const SIDE: f32 = 24.0;
const HEIGHT: f32 = 64.0;
const TEXT_LEFT: f32 = 60.0;
const PADDING: f32 = 20.0;
const TEXT_WIDTH: std::ops::RangeInclusive<f32> = 150.0..=340.0;
const SLIDE: f32 = 18.0;

const PLATE: D2D1_COLOR_F = color(0x17141d, 0.95);
const EDGE: D2D1_COLOR_F = color(0xffffff, 0.09);
const INK: D2D1_COLOR_F = color(0xf1eef6, 1.0);
const DIM: D2D1_COLOR_F = color(0xaca6b8, 1.0);
const AMBER: D2D1_COLOR_F = color(0xf2a93b, 1.0);
const GREEN: D2D1_COLOR_F = color(0x5fc98a, 1.0);
const RED: D2D1_COLOR_F = color(0xef5b4c, 1.0);

const fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a,
    }
}

/// Показывает плашку. Новая сразу сменяет прежнюю.
pub fn show(notice: Notice) {
    static SENDER: OnceLock<Sender<Notice>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || run(&rx));
        tx
    });
    let _ = sender.send(notice);
}

fn run(rx: &Receiver<Notice>) {
    let mut next = rx.recv().ok();
    while let Some(notice) = next.take() {
        // Окно живёт только пока видно плашку: в покое от неё не остаётся ничего.
        match Plate::open(&notice).and_then(|plate| plate.live(&notice, rx)) {
            Ok(newer) => next = newer,
            Err(e) => log::write(&format!("уведомление не показалось: {}", e.message())),
        }
        if next.is_none() {
            next = rx.recv().ok();
        }
    }
}

/// Насколько плашка видна: выезжает, стоит, тает.
fn presence(passed: f32, hold: f32) -> Option<f32> {
    let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    match passed {
        t if t < APPEAR => Some(ease(t / APPEAR)),
        t if t < APPEAR + hold => Some(1.0),
        t if t < APPEAR + hold + LEAVE => Some(1.0 - ease((t - APPEAR - hold) / LEAVE)),
        _ => None,
    }
}

struct Plate {
    window: HWND,
    memory: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    size: SIZE,
    place: POINT,
    scale: f32,
}

impl Plate {
    fn open(notice: &Notice) -> Result<Self> {
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let screen =
                screens::monitor_rect(monitor).map_or(RECT { right: 1920, bottom: 1080, ..Default::default() }, |(r, _)| r);
            let (mut dpi, mut same) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let scale = dpi as f32 / 96.0;

            let texts = Texts::new(notice)?;
            let width = TEXT_LEFT + texts.width() + PADDING;
            let size = SIZE { cx: (width * scale).ceil() as i32, cy: (HEIGHT * scale).ceil() as i32 };
            let side = (SIDE * scale) as i32;
            let x = if notice.right { screen.right - side - size.cx } else { screen.left + side };
            let place = POINT { x, y: screen.top + (TOP * scale) as i32 };

            static CLASS: OnceLock<()> = OnceLock::new();
            CLASS.get_or_init(|| {
                let class = WNDCLASSW { lpfnWndProc: Some(pass_on), lpszClassName: w!("KlipinToast"), ..Default::default() };
                RegisterClassW(&class);
            });
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            // Собираем по частям: при любом сбое уже созданное уберёт Drop.
            let memory = CreateCompatibleDC(None);
            let mut plate = Self {
                window: HWND::default(),
                memory,
                bitmap: HBITMAP::default(),
                before: HGDIOBJ::default(),
                size,
                place,
                scale,
            };
            let (x, y) = (place.x, place.y);
            plate.window = CreateWindowExW(
                style,
                w!("KlipinToast"),
                w!("Klipin"),
                WS_POPUP,
                x,
                y,
                size.cx,
                size.cy,
                None,
                None,
                None,
                None,
            )?;
            let header = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            plate.bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            plate.before = SelectObject(memory, plate.bitmap.into());
            plate.draw(notice, &texts, width)?;
            Ok(plate)
        }
    }

    fn draw(&self, notice: &Notice, texts: &Texts, width: f32) -> Result<()> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let dpi = 96.0 * self.scale;
            let properties = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: format, dpiX: dpi, dpiY: dpi, ..Default::default() };
            let target: ID2D1DCRenderTarget = factory.CreateDCRenderTarget(&properties)?;
            target.BindDC(self.memory, &RECT { right: self.size.cx, bottom: self.size.cy, ..Default::default() })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = |c: D2D1_COLOR_F| target.CreateSolidColorBrush(&c, None);

            target.BeginDraw();
            target.Clear(None);
            let plate = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.5, top: 0.5, right: width - 0.5, bottom: HEIGHT - 0.5 },
                radiusX: 12.0,
                radiusY: 12.0,
            };
            target.FillRoundedRectangle(&plate, &brush(PLATE)?);
            target.DrawRoundedRectangle(&plate, &brush(EDGE)?, 1.0, None);

            let accent = match notice.tone {
                Tone::Saved => GREEN,
                Tone::Marked => AMBER,
                Tone::Failed => RED,
            };
            let center = Vector2 { X: 32.0, Y: HEIGHT / 2.0 };
            target.FillEllipse(&D2D1_ELLIPSE { point: center, radiusX: 14.0, radiusY: 14.0 }, &brush(accent)?);
            let sign = brush(PLATE)?;
            let line = |from: (f32, f32), to: (f32, f32)| {
                let at = |(x, y): (f32, f32)| Vector2 { X: center.X + x, Y: center.Y + y };
                target.DrawLine(at(from), at(to), &sign, 2.4, None);
            };
            match notice.tone {
                Tone::Saved => {
                    line((-5.5, 0.5), (-1.5, 4.5));
                    line((-2.0, 4.5), (6.0, -4.0));
                }
                Tone::Marked => {
                    line((0.0, -5.5), (0.0, 5.5));
                    line((-5.5, 0.0), (5.5, 0.0));
                }
                Tone::Failed => {
                    line((0.0, -6.5), (0.0, 1.5));
                    line((0.0, 4.2), (0.0, 6.4));
                }
            }
            let place = |y| Vector2 { X: TEXT_LEFT, Y: y };
            let single = texts.detail.is_none();
            target.DrawTextLayout(
                place(if single { 22.0 } else { 12.5 }),
                &texts.title,
                &brush(INK)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            if let Some(detail) = &texts.detail {
                target.DrawTextLayout(place(33.0), detail, &brush(DIM)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
            target.EndDraw(None, None)
        }
    }

    /// Живёт до конца показа или до новой плашки.
    fn live(self, notice: &Notice, rx: &Receiver<Notice>) -> Result<Option<Notice>> {
        let hold = if notice.tone == Tone::Failed { 5.0 } else { 2.8 };
        let started = Instant::now();
        let mut shown = false;
        while let Some(seen) = presence(started.elapsed().as_secs_f32(), hold) {
            self.place(seen, notice.right)?;
            if !shown {
                let _ = unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
                shown = true;
            }
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            // Пока плашка просто стоит, перерисовывать нечего.
            let resting = seen == 1.0 && started.elapsed().as_secs_f32() > APPEAR;
            match rx.recv_timeout(if resting { FRAME * 8 } else { FRAME }) {
                Ok(newer) => return Ok(Some(newer)),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(None)
    }

    fn place(&self, seen: f32, right: bool) -> Result<()> {
        let shift = ((1.0 - seen) * SLIDE * self.scale) as i32;
        let at = POINT { x: self.place.x + if right { shift } else { -shift }, y: self.place.y };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (seen * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            UpdateLayeredWindow(
                self.window,
                None,
                Some(&at),
                Some(&self.size),
                Some(self.memory),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

extern "system" fn pass_on(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wide, long) }
}

impl Drop for Plate {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
            let _ = DestroyWindow(self.window);
        }
    }
}

struct Texts {
    title: IDWriteTextLayout,
    detail: Option<IDWriteTextLayout>,
}

impl Texts {
    fn new(notice: &Notice) -> Result<Self> {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let layout = |text: &str, size: f32, weight: DWRITE_FONT_WEIGHT| -> Result<IDWriteTextLayout> {
                let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
                let format: IDWriteTextFormat =
                    factory.CreateTextFormat(w!("Segoe UI"), None, weight, style, stretch, size, w!("ru"))?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = factory.CreateEllipsisTrimmingSign(&format)?;
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&trimming, &dots)?;
                let letters: Vec<u16> = text.encode_utf16().collect();
                factory.CreateTextLayout(&letters, &format, *TEXT_WIDTH.end(), HEIGHT)
            };
            let detail =
                (!notice.detail.is_empty()).then(|| layout(&notice.detail, 12.5, DWRITE_FONT_WEIGHT_NORMAL)).transpose()?;
            Ok(Self { title: layout(&notice.title, 14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?, detail })
        }
    }

    fn width(&self) -> f32 {
        let measure = |layout: &IDWriteTextLayout| {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            let _ = unsafe { layout.GetMetrics(&mut metrics) };
            metrics.width
        };
        let widest = measure(&self.title).max(self.detail.as_ref().map_or(0.0, measure));
        widest.clamp(*TEXT_WIDTH.start(), *TEXT_WIDTH.end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_slides_in_stays_and_leaves() {
        assert_eq!(presence(0.0, 3.0), Some(0.0));
        assert_eq!(presence(1.0, 3.0), Some(1.0));
        assert!(presence(APPEAR + 3.0 + LEAVE / 2.0, 3.0).is_some_and(|p| p > 0.0 && p < 0.5));
        assert_eq!(presence(10.0, 3.0), None);
    }

    /// Рисует плашки в файлы, чтобы посмотреть на них: `cargo test -- --ignored plates`.
    #[test]
    #[ignore]
    fn plates_as_pictures() {
        use windows::Win32::Graphics::Gdi::GetDIBits;
        let samples = [
            (Tone::Saved, "Клип сохранён", "Counter-Strike 2 · 1:04 · 187 МБ"),
            (Tone::Marked, "Метка", "Клип начнётся отсюда"),
            (Tone::Failed, "Клип не сохранился", "E:\\Videos\\Counter-Strike 2\\Counter-Strike 2 2026.12.24.mp4: нет места"),
        ];
        for (i, (tone, title, detail)) in samples.into_iter().enumerate() {
            let plate = Plate::open(&Notice { tone, title: title.into(), detail: detail.into(), right: false }).unwrap();
            let (w, h) = (plate.size.cx, plate.size.cy);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
            (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let out = Some(pixels.as_mut_ptr().cast());
            unsafe { GetDIBits(plate.memory, plate.bitmap, 0, h as u32, out, &mut info, DIB_RGB_COLORS) };
            std::fs::write(std::env::temp_dir().join(format!("klipin-plate-{i}-{w}x{h}.bgra")), pixels).unwrap();
        }
    }
}
