//! Свои звуки в настоящих форматах. Ogg Windows понимает не везде, его расшифровывает окно. Файлы делает ffmpeg, без него проверка пропускается.

use std::process::Command;

use klipin_recorder::win::sounds;

#[test]
fn common_formats_are_accepted() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["звук.mp3", "звук.wav", "звук.flac", "звук.m4a", "звук.wma"] {
        let file = dir.path().join(name);
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=9", "-ac", "1"])
            .arg(&file)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("SKIPPED: ffmpeg не сделал {name}");
            continue;
        }
        let id = sounds::import(&file, dir.path()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let stored = std::fs::metadata(sounds::folder(dir.path()).join("звук.pcm")).unwrap().len();
        // Шесть секунд стерео по два байта: длинное обрезано, моно стало стерео.
        assert_eq!(stored, 48_000 * 2 * 2 * 6, "{name}");
        sounds::forget(&id, dir.path()).unwrap();
    }
}
