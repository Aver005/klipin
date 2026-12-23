//! Сторож: держит запись отдельным процессом и поднимает её после падения. Драйвер может
//! уронить программу без единого слова, а запись должна жить. Он же показывает значок.

use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use super::control::{self, Watch};
use super::engine::RESTART_CODE;
use super::sounds::{self, Sound};
use super::toast::{self, Notice, Tone};
use super::tray::{self, Choice, Closer, Face, Mood};
use super::{status, system};
use crate::log;
use crate::settings::Settings;
use crate::{first_settings, settings_path};

const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// Проработала столько — падение случайное, снова поднимаем быстро.
const HEALTHY: Duration = Duration::from_secs(120);

/// Чего хочет владелец.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    Record,
    Pause,
    Quit,
}

#[derive(Clone)]
struct Will(Arc<(Mutex<Wish>, Condvar)>);

impl Will {
    fn new() -> Self {
        Self(Arc::new((Mutex::new(Wish::Record), Condvar::new())))
    }

    fn get(&self) -> Wish {
        *self.0 .0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, wish: Wish) {
        *self.0 .0.lock().unwrap_or_else(PoisonError::into_inner) = wish;
        self.0 .1.notify_all();
        if wish != Wish::Record {
            control::send("stop");
        }
    }

    /// Ждёт перемены желания, но не дольше `time`.
    fn wait(&self, time: Duration, while_wish: Wish) -> Wish {
        let guard = self.0 .0.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = self.0 .1.wait_timeout_while(guard, time, |wish| *wish == while_wish);
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

pub fn run(home: PathBuf) -> Result<(), String> {
    let will = Will::new();
    let commands = will.clone();
    let listened = control::listen(&control::GUARD, move |watch| {
        commands.set(match watch {
            Watch::Pause => Wish::Pause,
            Watch::Resume => Wish::Record,
            Watch::Quit => Wish::Quit,
        });
        true
    });
    listened.map_err(|e| e.message())?;
    let fallen = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Closer>();
    let keeper = {
        let (will, fallen, home) = (will.clone(), fallen.clone(), home.clone());
        std::thread::spawn(move || {
            if let Err(why) = keep(&will, &fallen, &home) {
                log::write(&why);
            }
            if let Ok(closer) = rx.recv() {
                closer.close();
            }
        })
    };
    let shown = tray::run(Box::new(Desk { will, fallen, home }), |closer| {
        let _ = tx.send(closer);
    });
    if let Err(e) = shown {
        // Без значка жить можно, без записи нет.
        log::write(&format!("значок не появился: {}", e.message()));
        drop(tx);
        let _ = keeper.join();
    }
    Ok(())
}

/// Держит запись живой, пока владелец не захочет выйти.
fn keep(will: &Will, fallen: &AtomicBool, home: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let job = Job::new()?;
    let mut pause = FIRST_PAUSE;
    loop {
        match will.get() {
            Wish::Quit => return Ok(()),
            Wish::Pause => {
                will.wait(LONGEST_PAUSE, Wish::Pause);
                continue;
            }
            Wish::Record => {}
        }
        let started = Instant::now();
        let mut child = Command::new(&exe).arg("record").spawn().map_err(|e| format!("запись не запустилась: {e}"))?;
        if let Err(why) = job.adopt(&child) {
            log::write(&format!("запись не закроется сама вместе со сторожем: {why}"));
        }
        let status = wait(&mut child, will).map_err(|e| e.to_string())?;
        // Вышла по просьбе. Что дальше, решает желание владельца: он мог уже передумать.
        if status.success() || status.code() == Some(RESTART_CODE as i32) {
            continue;
        }
        fallen.store(true, Ordering::Relaxed);
        if started.elapsed() > HEALTHY {
            pause = FIRST_PAUSE;
        }
        log::write(&format!("запись упала ({status}), поднимаю через {} с", pause.as_secs()));
        if system::somebody_here() {
            cry_out(home);
        }
        will.wait(pause, Wish::Record);
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Настройки читаем заново: сторож живёт долго, а владелец мог их сменить.
fn cry_out(home: &Path) {
    let settings = Settings::load(&settings_path(home), first_settings);
    sounds::configure(&settings, home);
    if settings.notices {
        let (title, detail) = ("Запись прервалась".into(), "Уже поднимаю, последние минуты пропали".into());
        toast::show(Notice { tone: Tone::Failed, title, detail, right: settings.notices_right });
    }
    sounds::play_now(Sound::Failed);
}

/// Ждёт конца записи. Просьбу остановиться повторяет: только что запущенная запись
/// ещё не слышит команд. Зависшую убивает.
fn wait(child: &mut Child, will: &Will) -> std::io::Result<ExitStatus> {
    const LOOK: Duration = Duration::from_millis(300);
    let mut patience = Patience::default();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let stopping = will.get() != Wish::Record;
        if stopping {
            control::send("stop");
        }
        if patience.is_over(stopping, status::read().map(|s| s.beat)) {
            log::write("запись не отвечает, закрываю её силой");
            child.kill()?;
        }
        std::thread::sleep(LOOK);
    }
}

/// Считает взгляды, а не время: пока комп спал, запись молчала законно.
#[derive(Default)]
struct Patience {
    stopping: u32,
    silent: u32,
    beat: Option<u64>,
}

impl Patience {
    /// Около 25 секунд: столько запись может дописывать последние клипы.
    const STOP_LOOKS: u32 = 85;
    /// Около 40 секунд: зависший поток видео запись успевает заметить сама.
    const SILENT_LOOKS: u32 = 135;

    fn is_over(&mut self, stopping: bool, beat: Option<u64>) -> bool {
        self.stopping = if stopping { self.stopping + 1 } else { 0 };
        // Доски ещё нет — запись только запускается, судить рано.
        let alive = beat.is_none() || beat != self.beat;
        self.silent = if alive { 0 } else { self.silent + 1 };
        self.beat = beat;
        self.stopping > Self::STOP_LOOKS || self.silent > Self::SILENT_LOOKS
    }
}

/// Показывает состояние записи и выполняет пункты меню.
struct Desk {
    will: Will,
    /// Запись хоть раз падала: пустая доска тогда не «запускается», а беда.
    fallen: Arc<AtomicBool>,
    home: PathBuf,
}

impl tray::Owner for Desk {
    fn face(&self) -> Face {
        let face = |mood, text: String| Face { mood, text };
        if self.will.get() != Wish::Record {
            return face(Mood::Paused, "Клипин на паузе".into());
        }
        let Some(status) = status::read() else {
            return if self.fallen.load(Ordering::Relaxed) {
                face(Mood::Trouble, "Клипин: запись упала, поднимаю".into())
            } else {
                face(Mood::Starting, "Клипин запускается".into())
            };
        };
        match (status.trouble, status.game) {
            (Some(trouble), _) => face(Mood::Trouble, format!("Клипин: {trouble}")),
            (None, Some(game)) => face(Mood::Fine, format!("Клипин пишет: {game}")),
            (None, None) => face(Mood::Fine, "Клипин пишет рабочий стол".into()),
        }
    }

    fn choose(&self, choice: Choice) {
        match choice {
            Choice::Save => drop(control::send("save")),
            Choice::Mark => drop(control::send("mark")),
            Choice::Pause => self.will.set(Wish::Pause),
            Choice::Resume => self.will.set(Wish::Record),
            Choice::Quit => self.will.set(Wish::Quit),
            Choice::Settings => report(open_window()),
            Choice::Folder => {
                let folder = Settings::load(&settings_path(&self.home), first_settings).folder;
                report(system::open_folder(&folder));
            }
        }
    }
}

fn report(result: Result<(), String>) {
    if let Err(why) = result {
        log::write(&why);
    }
}

/// Окно настроек лежит рядом. Если оно уже открыто, само выйдет вперёд.
pub fn open_window() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("klipin-window.exe");
    Command::new(&exe).spawn().map(drop).map_err(|e| format!("окно не открылось: {}: {e}", exe.display()))
}

/// Умер сторож — Windows сама закроет и запись, бесхозной она не останется.
struct Job(HANDLE);
// Ручку можно держать в любом потоке.
unsafe impl Send for Job {}

impl Job {
    fn new() -> Result<Self, String> {
        unsafe {
            let job = CreateJobObjectW(None, None).map_err(|e| e.message())?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&limits) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)
                .map_err(|e| e.message())?;
            Ok(Self(job))
        }
    }

    fn adopt(&self, child: &Child) -> Result<(), String> {
        unsafe { AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle())) }.map_err(|e| e.message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks(patience: &mut Patience, count: u32, stopping: bool, beat: impl Fn(u32) -> Option<u64>) -> bool {
        (0..count).any(|i| patience.is_over(stopping, beat(i)))
    }

    #[test]
    fn a_silent_recording_is_given_up_and_a_live_one_is_not() {
        assert!(!looks(&mut Patience::default(), 1000, false, |i| Some(i as u64 / 3)));
        assert!(!looks(&mut Patience::default(), 1000, false, |_| None));
        assert!(looks(&mut Patience::default(), 200, false, |_| Some(7)));
    }

    #[test]
    fn a_recording_that_does_not_stop_is_given_up() {
        assert!(!looks(&mut Patience::default(), 80, true, |i| Some(i as u64)));
        assert!(looks(&mut Patience::default(), 90, true, |i| Some(i as u64)));
    }
}
