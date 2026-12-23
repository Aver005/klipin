#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::process::ExitCode;

use klipin_recorder::log;
use klipin_recorder::settings::Settings;
use klipin_recorder::win::engine::{self, Finish};
use klipin_recorder::win::{control, dpi, gsi, guard, system};
use klipin_recorder::{first_settings, settings_path};
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = klipin_recorder::home();
    if let Err(e) = log::open(&home.join("klipin.log")) {
        eprintln!("журнал не открылся: {e}");
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] => start(home),
        ["record"] => return record(home),
        // Остановить можно и запись на паузе, поэтому просим сторожа, а без него саму запись.
        ["stop"] if control::send("quit") || control::send("stop") => Ok(()),
        ["save"] | ["mark"] | ["reload"] | ["pause"] | ["resume"] if control::send(words[0]) => Ok(()),
        ["save"] | ["mark"] | ["reload"] | ["pause"] | ["resume"] | ["stop"] => Err("Клипин не запущен".into()),
        ["autostart", "on"] => {
            std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| system::set_autostart(Some(&exe)))
        }
        ["autostart", "off"] => system::set_autostart(None),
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

fn start(home: PathBuf) -> Result<(), String> {
    if !control::claim("guard").map_err(|e| e.message())? {
        // Второй запуск означает «покажи программу».
        return guard::open_window();
    }
    dpi::use_real_pixels().map_err(|e| e.message())?;
    guard::run(settings_path(&home))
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
    let path = settings_path(&home);
    let settings = Settings::load(&path, first_settings);
    log::write("запись запущена");
    engine::run(path, settings, &home)
}
