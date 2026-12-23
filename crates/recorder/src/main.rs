#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::process::ExitCode;

use klipin_recorder::log;
use klipin_recorder::settings::Settings;
use klipin_recorder::win::{control, dpi, engine, gsi, guard, system};
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = home();
    if let Err(e) = log::open(&home.join("klipin.log")) {
        eprintln!("журнал не открылся: {e}");
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] => start(),
        ["record"] => record(home),
        ["save"] | ["mark"] | ["stop"] if control::send(words[0]) => Ok(()),
        ["save"] | ["mark"] | ["stop"] => Err("Клипин не запущен".into()),
        ["autostart", "on"] => system::set_autostart(true),
        ["autostart", "off"] => system::set_autostart(false),
        ["cs2", "off"] => gsi::remove_config(),
        _ => Err(format!("не знаю команду «{}». Есть: save, mark, stop, autostart on, autostart off, cs2 off", words.join(" "))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            log::write(&why);
            ExitCode::FAILURE
        }
    }
}

/// Папка с настройками и журналом. `KLIPIN_HOME` нужен проверкам, чтобы не трогать настоящую.
fn home() -> PathBuf {
    let path = |name| std::env::var_os(name).map(PathBuf::from);
    path("KLIPIN_HOME").or_else(|| path("LOCALAPPDATA").map(|p| p.join("Klipin"))).unwrap_or_default()
}

fn start() -> Result<(), String> {
    if !control::claim("guard").map_err(|e| e.message())? {
        return Err("Клипин уже запущен".into());
    }
    guard::run()
}

fn record(home: PathBuf) -> Result<(), String> {
    // Поток упал — падаем целиком: сторож поднимет, а полуживая запись хуже никакой.
    std::panic::set_hook(Box::new(|info| {
        log::write(&format!("сбой: {info}"));
        system::die(101);
    }));
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    if !control::claim("record").map_err(|e| e.message())? {
        return Err("запись уже идёт".into());
    }
    dpi::use_real_pixels().map_err(|e| e.message())?;
    system::raise_priority();
    let settings = Settings::load(&home.join("settings.json"), || {
        let folder = system::shadowplay_folder().map(PathBuf::from);
        let usual = Settings::default();
        Settings { folder: folder.unwrap_or(usual.folder.clone()), ..usual }
    });
    log::write("запись запущена");
    engine::run(settings, &home)
}
