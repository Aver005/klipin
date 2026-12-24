//! Поток видео: берёт кадры по сетке, отдаёт кодировщику и сам начинает заново, если экран
//! сменил режим или захват отвалился.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Graphics::Dxgi::IDXGIOutput;

use super::clock;
use super::d3d::raise_gpu_priority;
use super::desktop::DesktopGrabber;
use super::nvenc::{Encoded, InputFormat, Nvenc, Settings};
use super::nvfbc::{DriverGrabber, HAS_KEY};
use super::screens::Screen;
use crate::history::SECOND;
use crate::log;

/// Кадров в работе у кодировщика: три на группу B-кадров и запас на занятую видеокарту.
pub const POOL: usize = 8;
/// Секунд между опорными кадрами. С такой точностью начинается клип.
const GOP_SECONDS: u32 = 2;
/// Кадров не было столько: комп спал. Продолжать отрезок нельзя, в клип попала бы дыра.
const HOLE_SECONDS: i64 = 3;
const MAX_BITRATE: u32 = 80_000_000;
const RETRY: Duration = Duration::from_millis(300);
/// На запасном захвате время от времени пробуем вернуться к драйверу.
const RETRY_DRIVER: Duration = Duration::from_secs(60);

pub enum Grab {
    Frame,
    /// Сейчас кадра нет, но захват жив.
    Skip,
    Lost(String),
}

/// Источник кадров: кладёт свежий кадр экрана в поверхность кодировщика.
pub trait Grabber {
    fn name(&self) -> &'static str;
    fn is_spare(&self) -> bool {
        false
    }
    fn device(&self) -> *mut c_void;
    fn surfaces(&self) -> Vec<*mut c_void>;
    fn size(&self) -> (u32, u32);
    fn format(&self) -> InputFormat;
    fn grab(&mut self, slot: usize) -> Grab;
}

pub enum VideoEvent {
    /// Начался новый отрезок: дальше пойдут кадры этого размера.
    Started {
        size: (u32, u32),
        source: &'static str,
    },
    Frame(Encoded),
    Lost(String),
}

#[derive(Clone, Copy)]
pub struct VideoOptions {
    pub screen: Option<usize>,
    pub driver: bool,
    /// Частота сетки, она же частота в игре.
    pub fps: u32,
    pub quality: u8,
}

/// Общее с остальной программой: стоп, пропуск кадров на рабочем столе и счётчики.
#[derive(Default)]
pub struct VideoControl {
    stop: AtomicBool,
    /// Брать каждый N-й кадр сетки.
    pub step: AtomicU32,
    pub encoded: AtomicU64,
    pub dropped: AtomicU64,
}

pub struct Video {
    pub control: Arc<VideoControl>,
    thread: Option<JoinHandle<()>>,
}

impl Video {
    pub fn start(options: VideoOptions, send: impl Fn(VideoEvent) -> bool + Clone + Send + 'static) -> Self {
        let control = Arc::new(VideoControl { step: AtomicU32::new(1), ..Default::default() });
        let shared = control.clone();
        let thread = std::thread::spawn(move || run(options, &shared, send));
        Self { control, thread: Some(thread) }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.control.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(options: VideoOptions, control: &VideoControl, send: impl Fn(VideoEvent) -> bool + Clone + Send + 'static) {
    // Без этого занятая игрой видеокарта держит наши копии в очереди и кадры теряются.
    if let Err(status) = raise_gpu_priority() {
        log::write(&format!("приоритет видеокарты не поднялся: 0x{status:08x}"));
    }
    while !control.stop.load(Ordering::Relaxed) {
        let ended = open(options).and_then(|(screen, grabber)| record(options, control, screen, grabber, send.clone()));
        if let Err(why) = ended {
            if !send(VideoEvent::Lost(why)) {
                return;
            }
            std::thread::sleep(RETRY);
        }
    }
}

fn open(options: VideoOptions) -> Result<(Screen, Box<dyn Grabber>), String> {
    let screen = Screen::find(options.screen)?;
    let driver = if options.driver {
        DriverGrabber::open(&screen)
    } else {
        Err("драйвер выключен в настройках".into())
    };
    match driver {
        Ok(grabber) => Ok((screen, Box::new(grabber))),
        Err(driver) => match DesktopGrabber::open(&screen) {
            Ok(grabber) => {
                log::write(&format!("драйвер не пустил, беру захват Windows. {driver}"));
                Ok((screen, Box::new(grabber)))
            }
            Err(windows) => Err(format!("{driver}; {windows}")),
        },
    }
}

/// Пишет, пока захват жив. `Ok` — попросили остановиться.
fn record(
    options: VideoOptions,
    control: &VideoControl,
    screen: Screen,
    mut grabber: Box<dyn Grabber>,
    send: impl Fn(VideoEvent) -> bool + Send + Clone + 'static,
) -> Result<(), String> {
    let settings = Settings {
        size: grabber.size(),
        fps: options.fps,
        quality: options.quality,
        max_bitrate: MAX_BITRATE,
        gop: options.fps * GOP_SECONDS,
        input: grabber.format(),
    };
    let out = send.clone();
    let mut encoder =
        Nvenc::new(grabber.device(), &grabber.surfaces(), &settings, Box::new(move |frame| out(VideoEvent::Frame(frame))))?;
    if !send(VideoEvent::Started { size: grabber.size(), source: grabber.name() }) {
        return Ok(());
    }

    let mut grid = Grid::new(options.fps, clock::now());
    let scout = (grabber.is_spare() && options.driver && HAS_KEY).then(|| Scout::send(options.screen));
    while !control.stop.load(Ordering::Relaxed) {
        let step = control.step.load(Ordering::Relaxed).max(1) as i64;
        let now = wait_for(&screen.output, grid.due(step), grid.frame());
        let before = grid.last;
        let index = grid.take(now);
        if before >= 0 && index - before > HOLE_SECONDS * options.fps as i64 {
            return Err("кадры прерывались, начинаю новый отрезок".into());
        }
        if scout.as_ref().is_some_and(Scout::is_welcome) {
            return Err("драйвер снова пускает, перехожу на него".into());
        }
        let Some(slot) = encoder.slot(Duration::ZERO) else {
            control.dropped.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        match grabber.grab(slot) {
            Grab::Frame => {
                let (at, next) = (grid.time(index), grid.time(index + 1));
                encoder.encode(slot, at, next - at, false)?;
                control.encoded.fetch_add(1, Ordering::Relaxed);
            }
            Grab::Skip => encoder.release(slot),
            Grab::Lost(why) => return Err(why),
        }
    }
    Ok(())
}

/// Проверяет, не пускает ли снова драйвер. Проба длится до полсекунды, поэтому идёт в стороне:
/// кадры её не ждут.
struct Scout {
    welcome: Arc<AtomicBool>,
    dismissed: Arc<AtomicBool>,
}

impl Scout {
    fn send(screen: Option<usize>) -> Self {
        let scout = Self { welcome: Default::default(), dismissed: Default::default() };
        let (welcome, dismissed) = (scout.welcome.clone(), scout.dismissed.clone());
        std::thread::spawn(move || {
            while !welcome.load(Ordering::Relaxed) {
                std::thread::sleep(RETRY_DRIVER);
                if dismissed.load(Ordering::Relaxed) {
                    return;
                }
                let open = Screen::find(screen).and_then(|screen| DriverGrabber::open(&screen));
                welcome.store(open.is_ok(), Ordering::Relaxed);
            }
        });
        scout
    }

    fn is_welcome(&self) -> bool {
        self.welcome.load(Ordering::Relaxed)
    }
}

impl Drop for Scout {
    fn drop(&mut self) {
        self.dismissed.store(true, Ordering::Relaxed);
    }
}

/// Ровная сетка кадров: метки времени кратны одному кадру, даже если экран моргнул не вовремя.
struct Grid {
    start: i64,
    fps: i64,
    last: i64,
}

impl Grid {
    fn new(fps: u32, start: i64) -> Self {
        Self { start, fps: fps.max(1) as i64, last: -1 }
    }

    fn time(&self, index: i64) -> i64 {
        self.start + index * SECOND / self.fps
    }

    fn frame(&self) -> i64 {
        SECOND / self.fps
    }

    fn due(&self, step: i64) -> i64 {
        self.time(self.last + step)
    }

    /// Ближайший к `now` кадр сетки, но не раньше следующего за прошлым.
    fn take(&mut self, now: i64) -> i64 {
        let nearest = ((now - self.start) * self.fps + SECOND / 2).div_euclid(SECOND);
        self.last = nearest.max(self.last + 1);
        self.last
    }
}

/// Ждёт обновления экрана, на которое приходится нужный кадр. Спящий монитор обновлений
/// не шлёт, тогда ждём по часам.
fn wait_for(output: &IDXGIOutput, due: i64, frame: i64) -> i64 {
    loop {
        let before = clock::now();
        let waited = unsafe { output.WaitForVBlank() }.is_ok();
        let now = clock::now();
        if now >= due - frame / 8 {
            return now;
        }
        if !waited || now - before < SECOND / 10_000 {
            std::thread::sleep(Duration::from_nanos((due - now).max(0) as u64 * 100));
            return clock::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_stay_on_the_grid_when_the_screen_is_faster() {
        let mut grid = Grid::new(60, 0);
        // Экран 144 Гц: берём первое обновление у каждого кадра сетки.
        let mut taken = Vec::new();
        for refresh in 0..144 {
            let now = refresh * SECOND / 144;
            if now >= grid.due(1) - grid.frame() / 8 {
                taken.push(grid.take(now));
            }
        }
        assert_eq!(taken, (0..60).collect::<Vec<_>>());
    }

    #[test]
    fn half_rate_takes_every_second_frame() {
        let mut grid = Grid::new(60, 0);
        grid.take(0);
        assert_eq!(grid.due(2), 2 * SECOND / 60);
        assert_eq!(grid.take(grid.due(2)), 2);
    }

    #[test]
    fn a_stall_skips_frames_and_never_goes_back() {
        let mut grid = Grid::new(60, 0);
        grid.take(0);
        assert_eq!(grid.take(SECOND), 60);
        assert_eq!(grid.take(SECOND), 61);
    }
}
