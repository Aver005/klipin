//! Сторож: держит запись отдельным процессом и поднимает её после падения. Драйвер может
//! уронить программу без единого слова, а запись должна жить. Он же показывает значок.

use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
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
use super::tray::{self, Choice, Closer, Face, Mood};
use super::{status, system};
use crate::log;
use crate::settings::Settings;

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

pub fn run(settings_path: PathBuf) -> Result<(), String> {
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
    let watched = will.clone();
    tray::run(Box::new(Desk { will, settings_path }), move |closer| start_keeping(watched, closer)).map_err(|e| {
        // Без значка жить можно, без записи нет.
        log::write(&format!("значок не появился: {}", e.message()));
        e.message()
    })
}

fn start_keeping(will: Will, closer: Closer) {
    std::thread::spawn(move || {
        if let Err(why) = keep(&will) {
            log::write(&why);
        }
        closer.close();
    });
}

/// Держит запись живой, пока владелец не захочет выйти.
fn keep(will: &Will) -> Result<(), String> {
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
        if status.success() {
            // Остановили запись напрямую, без паузы: значит, уходим совсем.
            if will.get() == Wish::Record {
                return Ok(());
            }
            continue;
        }
        if status.code() == Some(RESTART_CODE as i32) {
            continue;
        }
        if started.elapsed() > HEALTHY {
            pause = FIRST_PAUSE;
        }
        log::write(&format!("запись упала ({status}), поднимаю через {} с", pause.as_secs()));
        if system::somebody_here() {
            sounds::play_now(Sound::Alarm);
        }
        will.wait(pause, Wish::Record);
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Ждёт конца записи. Просьбу остановиться повторяет: только что запущенная запись
/// ещё не слышит команд.
fn wait(child: &mut Child, will: &Will) -> std::io::Result<ExitStatus> {
    const LOOK: Duration = Duration::from_millis(300);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if will.get() != Wish::Record {
            control::send("stop");
        }
        std::thread::sleep(LOOK);
    }
}

/// Показывает состояние записи и выполняет пункты меню.
struct Desk {
    will: Will,
    settings_path: PathBuf,
}

impl tray::Owner for Desk {
    fn face(&self) -> Face {
        if self.will.get() == Wish::Pause {
            return Face { mood: Mood::Paused, text: "Клипин на паузе".into() };
        }
        let Some(status) = status::read() else {
            return Face { mood: Mood::Paused, text: "Клипин запускается".into() };
        };
        match (status.trouble, status.game) {
            (Some(trouble), _) => Face { mood: Mood::Trouble, text: format!("Клипин: {trouble}") },
            (None, Some(game)) => Face { mood: Mood::Fine, text: format!("Клипин пишет: {game}") },
            (None, None) => Face { mood: Mood::Fine, text: "Клипин пишет рабочий стол".into() },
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
                let folder = Settings::load(&self.settings_path, Settings::default).folder;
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
