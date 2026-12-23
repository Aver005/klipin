#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use klipin_recorder::log;
use klipin_recorder::settings::Settings;
use klipin_recorder::win::engine::{self, Finish};
use klipin_recorder::win::{autostart, control, dpi, gsi, guard, system};
use klipin_recorder::{first_settings, settings_path};
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Раньше всего остального: прежняя версия ещё работает и пишет в свои файлы.
    if args == ["stop", "--wait"] {
        return if stop_and_wait() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let home = klipin_recorder::home();
    if let Err(e) = log::open(&home.join("klipin.log")) {
        eprintln!("журнал не открылся: {e}");
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] => start(home),
        [autostart::FLAG] => {
            autostart::remember(&home);
            start(home)
        }
        ["record"] => return record(home),
        // Остановить можно и запись на паузе, поэтому просим сторожа, а без него саму запись.
        ["stop"] if control::send("quit") || control::send("stop") => Ok(()),
        ["save"] | ["mark"] | ["reload"] | ["pause"] | ["resume"] if control::send(words[0]) => Ok(()),
        ["save"] | ["mark"] | ["reload"] | ["pause"] | ["resume"] | ["stop"] => Err("Клипин не запущен".into()),
        ["autostart", switch @ ("on" | "off")] => exe().and_then(|exe| autostart::set(&exe, *switch == "on")),
        ["installed"] => installed(&home),
        ["removed"] => removed(&home),
        ["cs2", "off"] => gsi::remove_config(),
        _ => Err(format!("не знаю команду «{}». {COMMANDS}", words.join(" "))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            log::write(&why);
            ExitCode::FAILURE
        }
    }
}

const COMMANDS: &str = "Есть: save, mark, pause, resume, stop, autostart on, autostart off, cs2 off";

/// Останавливает и ждёт, пока допишется последний клип: установщику нужны свободные файлы.
fn stop_and_wait() -> bool {
    const LONGEST: Duration = Duration::from_secs(25);
    let started = Instant::now();
    let is_alive = || control::is_heard("quit") || control::is_heard("stop");
    while is_alive() {
        if started.elapsed() > LONGEST {
            return false;
        }
        let _ = control::send("quit") || control::send("stop");
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

/// След удаления: настройки остались, но ставят нас заново, а не обновляют.
const REMOVED: &str = "removed";

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

/// Зовёт установщик, когда всё уже на месте. Автозапуск включаем только на новом месте:
/// при обновлении владелец мог выключить его сам.
fn installed(home: &Path) -> Result<(), String> {
    let was_removed = std::fs::remove_file(home.join(REMOVED)).is_ok();
    if was_removed || !settings_path(home).exists() {
        autostart::set(&exe()?, true)
    } else {
        autostart::relocate(&exe()?)
    }
}

/// Зовёт удаление: убираем следы, которых установщик не знает.
fn removed(home: &Path) -> Result<(), String> {
    let _ = std::fs::write(home.join(REMOVED), "");
    autostart::set(&exe()?, false)?;
    gsi::remove_config()
}

fn start(home: PathBuf) -> Result<(), String> {
    if !control::claim("guard").map_err(|e| e.message())? {
        // Второй запуск означает «покажи программу».
        return guard::open_window();
    }
    dpi::use_real_pixels().map_err(|e| e.message())?;
    guard::run(home)
}

fn record(home: PathBuf) -> ExitCode {
    // Поток упал — падаем целиком: сторож поднимет, а полуживая запись хуже никакой.
    std::panic::set_hook(Box::new(|info| {
        log::write(&format!("сбой: {info}"));
        system::die(101);
    }));
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    match try_record(home) {
        Ok(finish) => ExitCode::from(engine::exit_code(finish) as u8),
        Err(why) => {
            log::write(&why);
            ExitCode::FAILURE
        }
    }
}

fn try_record(home: PathBuf) -> Result<Finish, String> {
    if !control::claim("record").map_err(|e| e.message())? {
        return Err("запись уже идёт".into());
    }
    dpi::use_real_pixels().map_err(|e| e.message())?;
    system::raise_priority();
    let settings = Settings::load(&settings_path(&home), first_settings);
    log::write("запись запущена");
    engine::run(settings, &home)
}
