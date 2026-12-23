//! Сторож: держит запись отдельным процессом и поднимает её после падения. Драйвер может
//! уронить программу без единого слова, а запись должна жить.

use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use super::sounds::{self, Sound};
use super::system;
use crate::log;

const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// Проработала столько — падение случайное, снова поднимаем быстро.
const HEALTHY: Duration = Duration::from_secs(120);

pub fn run() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let job = Job::new()?;
    let mut pause = FIRST_PAUSE;
    loop {
        let started = Instant::now();
        let mut child = Command::new(&exe).arg("record").spawn().map_err(|e| format!("запись не запустилась: {e}"))?;
        if let Err(why) = job.adopt(&child) {
            log::write(&format!("запись не закроется сама вместе со сторожем: {why}"));
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(());
        }
        if started.elapsed() > HEALTHY {
            pause = FIRST_PAUSE;
        }
        log::write(&format!("запись упала ({status}), поднимаю через {} с", pause.as_secs()));
        if system::somebody_here() {
            sounds::play_now(Sound::Alarm);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Умер сторож — Windows сама закроет и запись, бесхозной она не останется.
struct Job(HANDLE);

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
