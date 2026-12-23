//! Клип на диск: имя, папка игры и запись файла.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use crate::aac;
use crate::history::{AudioPacket, Clip, VideoPacket};
use crate::mp4::{Mp4Writer, Stamp, TrackKind, TrackSpec, VideoCodec};
use crate::sound::RATE;

#[derive(Clone, Debug)]
pub struct AudioFormat {
    pub title: String,
    pub channels: u16,
    pub bytes_per_second: u32,
}

/// Папка и имя по образцу ShadowPlay: `Counter-Strike 2\Counter-Strike 2 2026.12.24 - 01.22.33.mp4`.
pub fn path_for(folder: &Path, game: &str, time: &str, part: Option<usize>) -> PathBuf {
    let game = safe_name(game);
    let part = part.map(|n| format!(" ({n})")).unwrap_or_default();
    folder.join(&game).join(format!("{game} {time}{part}.mp4"))
}

/// То же имя, но не занятое: второе нажатие в ту же секунду не затрёт первый клип.
pub fn free_path(folder: &Path, game: &str, time: &str, part: Option<usize>) -> PathBuf {
    let wanted = path_for(folder, game, time, part);
    let numbered = (part.unwrap_or(1) + 1..).map(|n| path_for(folder, game, time, Some(n)));
    std::iter::once(wanted).chain(numbered).find(|path| !path.exists()).unwrap_or_default()
}

fn safe_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*®™©"#.contains(*c)).take(80).collect();
    let trimmed = kept.trim().trim_end_matches('.').trim_end();
    if trimmed.is_empty() {
        "Desktop".into()
    } else {
        trimmed.into()
    }
}

/// Пишет во временный файл и переименовывает: недописанный клип не притворится готовым.
pub fn write(path: &Path, clip: &Clip, audio: &[AudioFormat]) -> io::Result<u64> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = path.with_extension("part");
    let written = write_draft(&draft, clip, audio).and_then(|size| fs::rename(&draft, path).map(|()| size));
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written
}

fn write_draft(path: &Path, clip: &Clip, audio: &[AudioFormat]) -> io::Result<u64> {
    let mut writer = Mp4Writer::new(BufWriter::with_capacity(1 << 20, File::create(path)?), specs(clip, audio)?)?;
    let mut video = clip.video.iter().peekable();
    let mut tracks: Vec<_> = clip.audio.iter().map(|t| t.iter().peekable()).collect();
    // Дорожки идут вперемешку по времени, чтобы плеер не прыгал по файлу.
    loop {
        let sound = tracks.iter_mut().enumerate().filter_map(|(i, t)| t.peek().map(|p| (p.pts, i))).min();
        match (video.peek(), sound) {
            (Some(frame), Some((at, i))) if at < frame.dts => write_sound(&mut writer, i, tracks[i].next())?,
            (Some(_), _) => write_frame(&mut writer, video.next())?,
            (None, Some((_, i))) => write_sound(&mut writer, i, tracks[i].next())?,
            (None, None) => break,
        }
    }
    let file = writer.finish()?.into_inner()?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

type Writer = Mp4Writer<BufWriter<File>>;

fn write_frame(writer: &mut Writer, frame: Option<&VideoPacket>) -> io::Result<()> {
    let Some(p) = frame else { return Ok(()) };
    writer.write_sample(0, Stamp { pts: p.pts, dts: p.dts }, &p.data.load()?, p.key)
}

fn write_sound(writer: &mut Writer, track: usize, packet: Option<&AudioPacket>) -> io::Result<()> {
    let Some(p) = packet else { return Ok(()) };
    writer.write_sample(track + 1, p.pts, &p.data.load()?, true)
}

fn specs(clip: &Clip, audio: &[AudioFormat]) -> io::Result<Vec<TrackSpec>> {
    let (width, height) = clip.format.size;
    let config = clip.format.config.clone();
    let kind = TrackKind::Video { codec: VideoCodec::Hevc, width: width as u16, height: height as u16, config };
    let mut specs = vec![TrackSpec { kind, name: "Видео".into() }];
    for format in audio {
        let asc = aac::audio_specific_config(RATE as u32, format.channels as u8)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "неизвестный формат звука"))?;
        let bitrate = format.bytes_per_second * 8;
        let kind = TrackKind::Audio { rate: RATE as u32, channels: format.channels, asc: asc.to_vec(), bitrate };
        specs.push(TrackSpec { kind, name: format.title.clone() });
    }
    Ok(specs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_windows() {
        let path = path_for(Path::new("E:/Videos"), "Tom: \"The\" Game™?", "2026.12.24 - 01.22.33", None);
        assert_eq!(path, Path::new("E:/Videos/Tom The Game/Tom The Game 2026.12.24 - 01.22.33.mp4"));
        assert_eq!(safe_name(" .. "), "Desktop");
        assert_eq!(safe_name("Игра."), "Игра");
    }

    #[test]
    fn a_taken_name_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let first = free_path(dir.path(), "A", "t", None);
        fs::create_dir_all(first.parent().unwrap()).unwrap();
        fs::write(&first, "1").unwrap();
        let second = free_path(dir.path(), "A", "t", None);
        assert!(second.ends_with("A/A t (2).mp4"));
        fs::write(&second, "2").unwrap();
        assert!(free_path(dir.path(), "A", "t", Some(2)).ends_with("A/A t (3).mp4"));
    }

    #[test]
    fn parts_get_numbers() {
        let path = path_for(Path::new("x"), "A", "t", Some(2));
        assert!(path.ends_with("A/A t (2).mp4"));
    }
}
