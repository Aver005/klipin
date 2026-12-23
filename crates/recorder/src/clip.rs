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

/// Имя по образцу ShadowPlay: `Counter-Strike 2 2026.12.24 - 01.22.33`.
pub const USUAL_NAME: &str = "{игра} {дата} - {время}";
/// Имя, от которого после чистки ничего не осталось.
const NAMELESS: &str = "Desktop";

/// Как назвать клип и куда положить.
#[derive(Clone, Debug)]
pub struct Naming {
    pub folder: PathBuf,
    pub split_by_game: bool,
    pub template: String,
}

/// Дата `2026.12.24` и время `01.22.33`.
#[derive(Clone, Debug)]
pub struct Moment {
    pub date: String,
    pub time: String,
}

impl Naming {
    pub fn path(&self, game: &str, at: &Moment, part: Option<usize>) -> PathBuf {
        let folder = if self.split_by_game { self.folder.join(safe_name(game)) } else { self.folder.clone() };
        let name = self.template.replace("{игра}", game).replace("{дата}", &at.date).replace("{время}", &at.time);
        let part = part.map(|n| format!(" ({n})")).unwrap_or_default();
        folder.join(format!("{}{part}.mp4", safe_name(&name)))
    }

    /// То же имя, но не занятое: второй клип не затрёт первый, даже если в имени нет времени.
    pub fn free_path(&self, game: &str, at: &Moment, part: Option<usize>) -> PathBuf {
        let wanted = self.path(game, at, part);
        let numbered = (part.unwrap_or(1) + 1..).map(|n| self.path(game, at, Some(n)));
        std::iter::once(wanted).chain(numbered).find(|path| !path.exists()).unwrap_or_default()
    }
}

/// Имена, которые Windows с древних времён считает устройствами.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];

/// Имя, которое примет Windows.
pub fn safe_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*®™©"#.contains(*c)).take(120).collect();
    let trimmed = kept.trim().trim_end_matches('.').trim_end();
    if trimmed.is_empty() {
        return NAMELESS.into();
    }
    let base = trimmed.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let is_device = DEVICES.contains(&base.trim_end_matches(|c: char| c.is_ascii_digit()));
    if is_device {
        format!("_{trimmed}")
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

    fn naming(folder: &Path, split_by_game: bool, template: &str) -> Naming {
        Naming { folder: folder.into(), split_by_game, template: template.into() }
    }

    fn moment() -> Moment {
        Moment { date: "2026.12.24".into(), time: "01.22.33".into() }
    }

    #[test]
    fn names_are_safe_for_windows() {
        let path = naming(Path::new("E:/Videos"), true, USUAL_NAME).path("Tom: \"The\" Game™?", &moment(), None);
        assert_eq!(path, Path::new("E:/Videos/Tom The Game/Tom The Game 2026.12.24 - 01.22.33.mp4"));
        assert_eq!(safe_name(" .. "), "Desktop");
        assert_eq!(safe_name("Игра."), "Игра");
        assert_eq!((safe_name("NUL"), safe_name("com1.x")), ("_NUL".into(), "_com1.x".into()));
        assert_eq!(safe_name("Control"), "Control");
    }

    #[test]
    fn the_name_follows_the_template() {
        let together = naming(Path::new("x"), false, "{дата}_{время} ({игра})");
        assert_eq!(together.path("CS2", &moment(), None), Path::new("x/2026.12.24_01.22.33 (CS2).mp4"));
        // Косая черта в имени не должна увести клип в другую папку.
        assert_eq!(naming(Path::new("x"), false, "../{игра}/a").path("CS2", &moment(), None), Path::new("x/..CS2a.mp4"));
    }

    #[test]
    fn a_taken_name_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let naming = naming(dir.path(), true, "клип");
        let first = naming.free_path("A", &moment(), None);
        fs::create_dir_all(first.parent().unwrap()).unwrap();
        fs::write(&first, "1").unwrap();
        let second = naming.free_path("A", &moment(), None);
        assert!(second.ends_with("A/клип (2).mp4"));
        fs::write(&second, "2").unwrap();
        assert!(naming.free_path("A", &moment(), Some(2)).ends_with("A/клип (3).mp4"));
    }
}
