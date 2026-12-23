//! Память последних минут: сжатые кадры и звук. Старое уходит целыми группами кадров,
//! поэтому любой вырезанный клип начинается с опорного кадра и сразу играет.

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::spool::{Data, Spool};

/// Одна секунда в единицах всех меток времени (100 нс).
pub const SECOND: i64 = 10_000_000;

/// Картинка начинается с опорного кадра, он раньше нужного времени. Звук держим с запасом под него.
const SOUND_MARGIN: i64 = 5 * SECOND;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoFormat {
    pub size: (u32, u32),
    /// Запись `hvcC` для MP4.
    pub config: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct VideoPacket {
    pub pts: i64,
    pub dts: i64,
    pub key: bool,
    pub data: Data,
}

#[derive(Clone, Debug)]
pub struct AudioPacket {
    pub pts: i64,
    pub data: Data,
}

/// Отрезок с одним размером кадра. Игра сменила разрешение — начинается новый.
struct Epoch {
    format: Arc<VideoFormat>,
    packets: VecDeque<VideoPacket>,
    /// Столько первых кадров уже на диске.
    on_disk: usize,
}

/// Готовый к записи кусок. Данные общие с памятью, копии нет.
#[derive(Clone, Debug)]
pub struct Clip {
    pub format: Arc<VideoFormat>,
    pub video: Vec<VideoPacket>,
    pub audio: Vec<Vec<AudioPacket>>,
}

impl Clip {
    pub fn duration(&self) -> i64 {
        let times = || self.video.iter().map(|p| p.pts);
        times().max().unwrap_or(0) - times().min().unwrap_or(0)
    }
}

pub struct Limits {
    /// Столько помним всегда.
    pub keep: i64,
    pub max_bytes: usize,
    /// Папка для временного файла, куда уходит удержанное метками.
    pub spool: PathBuf,
}

pub struct History {
    limits: Limits,
    epochs: VecDeque<Epoch>,
    audio: Vec<VecDeque<AudioPacket>>,
    /// Занято в памяти, без того, что на диске.
    bytes: usize,
    /// Начиная с этого времени ничего не забываем.
    pin: Option<i64>,
    spool: Option<(Arc<Spool>, u64)>,
    trouble: Option<io::Error>,
}

impl History {
    pub fn new(audio_tracks: usize, limits: Limits) -> Self {
        Self {
            limits,
            epochs: VecDeque::new(),
            audio: (0..audio_tracks).map(|_| VecDeque::new()).collect(),
            bytes: 0,
            pin: None,
            spool: None,
            trouble: None,
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn held(&self) -> i64 {
        let first = self.epochs.front().and_then(|e| e.packets.front());
        let last = self.epochs.back().and_then(|e| e.packets.back());
        first.zip(last).map_or(0, |(a, b)| b.pts - a.pts)
    }

    /// Держать всё с этого времени, сколько бы ни прошло. `None` — забывать как обычно.
    pub fn pin(&mut self, from: Option<i64>) {
        self.pin = from;
        if from.is_none() {
            // Сам файл живёт, пока на него ссылаются кадры и недописанные клипы.
            self.spool = None;
        }
    }

    /// Новая папка для временного файла. Начатый файл остаётся, где был.
    pub fn set_spool(&mut self, folder: PathBuf) {
        self.limits.spool = folder;
    }

    /// Диск не принял удержанное. Отдаёт ошибку один раз.
    pub fn take_trouble(&mut self) -> Option<io::Error> {
        self.trouble.take()
    }

    pub fn begin(&mut self, format: VideoFormat) {
        self.epochs.push_back(Epoch { format: Arc::new(format), packets: VecDeque::new(), on_disk: 0 });
    }

    pub fn push_video(&mut self, packet: VideoPacket) {
        let Some(epoch) = self.epochs.back_mut() else { return };
        if epoch.packets.is_empty() && !packet.key {
            return;
        }
        let newest = packet.pts;
        self.bytes += packet.data.in_memory();
        epoch.packets.push_back(packet);
        self.forget(newest);
        self.unload(newest);
    }

    pub fn push_audio(&mut self, track: usize, packet: AudioPacket) {
        // Картинки может не быть всю ночь, а звук идёт: свой край у него отдельный.
        let edge = packet.pts - self.limits.keep;
        let edge = self.pin.map_or(edge, |pin| pin.min(edge)) - SOUND_MARGIN;
        self.bytes += packet.data.in_memory();
        self.audio[track].push_back(packet);
        self.drop_audio(track, edge);
    }

    fn drop_audio(&mut self, track: usize, before: i64) {
        let track = &mut self.audio[track];
        while track.front().is_some_and(|p| p.pts < before) {
            self.bytes -= track.pop_front().map_or(0, |p| p.data.in_memory());
        }
    }

    fn is_pinned(&self, group_end: i64) -> bool {
        self.pin.is_some_and(|pin| group_end > pin)
    }

    fn forget(&mut self, newest: i64) {
        while let Some(next) = self.second_group_start() {
            let fits = next > newest - self.limits.keep && self.bytes <= self.limits.max_bytes;
            if fits || self.is_pinned(next) {
                break;
            }
            self.drop_first_group(next);
        }
    }

    /// Удержанное меткой и старое переносит на диск, чтобы не занять память игры.
    fn unload(&mut self, newest: i64) {
        while self.pin.is_some() && self.trouble.is_none() {
            let Some((epoch, end)) = self.first_group_in_memory() else { return };
            let group_end = self.epochs[epoch].packets.get(end).or_else(|| self.epochs.get(epoch + 1)?.packets.front());
            let Some(group_end) = group_end.map(|p| p.pts) else { return };
            if group_end > newest - self.limits.keep && self.bytes <= self.limits.max_bytes {
                return;
            }
            if let Err(e) = self.unload_group(epoch, end) {
                // Метку не снимаем: хозяин памяти сперва спасёт то, что она держит.
                self.trouble = Some(e);
                return;
            }
        }
    }

    /// Отрезок и конец его первой группы, которая ещё в памяти.
    fn first_group_in_memory(&self) -> Option<(usize, usize)> {
        let index = self.epochs.iter().position(|e| e.on_disk < e.packets.len())?;
        let epoch = &self.epochs[index];
        let next = epoch.packets.range(epoch.on_disk + 1..).position(|p| p.key);
        Some((index, next.map_or(epoch.packets.len(), |n| epoch.on_disk + 1 + n)))
    }

    fn unload_group(&mut self, index: usize, end: usize) -> io::Result<()> {
        if self.spool.is_none() {
            self.spool = Some((Arc::new(Spool::create(&self.limits.spool)?), 0));
        }
        let Some((spool, at)) = self.spool.as_mut() else { return Ok(()) };
        let epoch = &mut self.epochs[index];
        for packet in epoch.packets.range_mut(epoch.on_disk..end) {
            let length = packet.data.len();
            packet.data.move_to(spool, *at)?;
            *at += length as u64;
            self.bytes -= length;
            epoch.on_disk += 1;
        }
        Ok(())
    }

    fn second_group_start(&self) -> Option<i64> {
        let mut epochs = self.epochs.iter();
        let same = epochs.next()?.packets.iter().skip(1).find(|p| p.key);
        same.or_else(|| epochs.find_map(|e| e.packets.front())).map(|p| p.pts)
    }

    fn drop_first_group(&mut self, next: i64) {
        let Some(epoch) = self.epochs.front_mut() else { return };
        while let Some(packet) = epoch.packets.pop_front() {
            self.bytes -= packet.data.in_memory();
            epoch.on_disk = epoch.on_disk.saturating_sub(1);
            if epoch.packets.front().is_some_and(|p| p.key) {
                break;
            }
        }
        if epoch.packets.is_empty() {
            self.epochs.pop_front();
        }
        for track in 0..self.audio.len() {
            self.drop_audio(track, next);
        }
    }

    /// Всё между `from` и `to`, по куску на каждый размер кадра. Начало сдвигается назад
    /// до опорного кадра.
    pub fn cut(&self, from: i64, to: i64) -> Vec<Clip> {
        self.epochs.iter().filter_map(|epoch| self.cut_epoch(epoch, from, to)).collect()
    }

    fn cut_epoch(&self, epoch: &Epoch, from: i64, to: i64) -> Option<Clip> {
        let packets = &epoch.packets;
        if packets.back()?.pts < from {
            return None;
        }
        let start =
            packets.iter().rposition(|p| p.key && p.pts <= from).or_else(|| packets.iter().position(|p| p.key && p.pts <= to))?;
        // Режем в порядке декодирования: B-кадру у края нужен опорный кадр чуть позже края.
        let end = packets.iter().rposition(|p| p.pts <= to).filter(|&end| end >= start)?;
        let video: Vec<_> = packets.range(start..=end).cloned().collect();
        let first = video.first()?.pts;
        let last = video.iter().map(|p| p.pts).max()?;
        let audio = self.audio.iter().map(|t| t.iter().filter(|p| p.pts >= first && p.pts <= last).cloned().collect()).collect();
        Some(Clip { format: epoch.format.clone(), video, audio })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: i64 = SECOND / 30;

    fn history(tracks: usize, seconds: i64, max_bytes: usize) -> History {
        History::new(tracks, Limits { keep: seconds * SECOND, max_bytes, spool: std::env::temp_dir() })
    }

    fn format(width: u32) -> VideoFormat {
        VideoFormat { size: (width, 1080), config: vec![1] }
    }

    /// Тридцать кадров в секунду, опорный раз в секунду, звук по пакету на кадр.
    fn fill(h: &mut History, from_second: i64, seconds: i64) {
        for i in from_second * 30..(from_second + seconds) * 30 {
            let pts = i * FRAME;
            h.push_audio(0, AudioPacket { pts, data: vec![0; 10].into() });
            h.push_video(VideoPacket { pts, dts: pts, key: i % 30 == 0, data: vec![0; 100].into() });
        }
    }

    #[test]
    fn keeps_the_asked_length_and_starts_on_a_keyframe() {
        let mut h = history(1, 5, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        assert!(h.held() >= 5 * SECOND - FRAME && h.held() < 6 * SECOND, "{}", h.held());
        let clips = h.cut(0, i64::MAX);
        assert!(clips[0].video[0].key);
        let sound: usize = clips[0].audio.iter().flatten().map(|p| p.data.len()).sum();
        assert_eq!(h.bytes(), clips[0].video.iter().map(|p| p.data.len()).sum::<usize>() + sound);
    }

    #[test]
    fn a_cut_reaches_back_to_the_keyframe() {
        let mut h = history(1, 60, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        let clip = &h.cut(10 * SECOND + SECOND / 2, 15 * SECOND)[0];
        assert_eq!(clip.video[0].pts, 300 * FRAME);
        assert!((clip.duration() - 5 * SECOND).abs() <= FRAME);
        assert!(clip.audio[0].iter().all(|p| p.pts >= 300 * FRAME && p.pts <= 15 * SECOND));
    }

    #[test]
    fn a_new_frame_size_gives_a_second_clip_and_loses_nothing() {
        let mut h = history(1, 60, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 10);
        h.begin(format(2560));
        fill(&mut h, 10, 5);
        let clips = h.cut(5 * SECOND, i64::MAX);
        let widths: Vec<_> = clips.iter().map(|c| c.format.size.0).collect();
        assert_eq!(widths, [1920, 2560]);
        assert_eq!(clips.iter().map(|c| c.video.len()).sum::<usize>(), 300);
        assert_eq!(h.cut(12 * SECOND, i64::MAX).len(), 1);
    }

    #[test]
    fn old_sizes_leave_the_memory() {
        let mut h = history(1, 5, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 10);
        h.begin(format(2560));
        fill(&mut h, 10, 20);
        assert_eq!(h.cut(0, i64::MAX).len(), 1);
        assert!(h.held() < 6 * SECOND);
    }

    #[test]
    fn the_byte_limit_drops_whole_groups_but_keeps_the_last() {
        let mut h = history(1, 60, 10_000);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        assert!(h.bytes() <= 10_000);
        assert!(h.cut(0, i64::MAX)[0].video[0].key);
        let mut tiny = history(1, 60, 1);
        tiny.begin(format(1920));
        fill(&mut tiny, 0, 3);
        assert!(!tiny.cut(0, i64::MAX).is_empty());
    }

    #[test]
    fn the_end_keeps_the_frame_other_frames_lean_on() {
        let mut h = history(0, 60, usize::MAX);
        h.begin(format(1920));
        for (decoded, shown) in [0, 3, 1, 2, 6, 4, 5].into_iter().enumerate() {
            h.push_video(VideoPacket { pts: shown, dts: decoded as i64, key: shown == 0, data: vec![0].into() });
        }
        let shown = |to| h.cut(0, to)[0].video.iter().map(|p| p.pts).collect::<Vec<_>>();
        assert_eq!(shown(4), [0, 3, 1, 2, 6, 4]);
        assert_eq!(shown(2), [0, 3, 1, 2]);
    }

    #[test]
    fn sound_without_picture_does_not_pile_up() {
        let mut h = history(1, 5, usize::MAX);
        for i in 0..1000 {
            h.push_audio(0, AudioPacket { pts: i * SECOND, data: vec![0; 10].into() });
        }
        assert!(h.bytes() <= 120, "{}", h.bytes());
    }

    #[test]
    fn nothing_is_kept_before_the_first_keyframe() {
        let mut h = history(0, 1, usize::MAX);
        h.push_video(VideoPacket { pts: 0, dts: 0, key: true, data: vec![1].into() });
        h.begin(format(1920));
        h.push_video(VideoPacket { pts: 1, dts: 1, key: false, data: vec![1].into() });
        assert_eq!(h.bytes(), 0);
        assert!(h.cut(0, 10).is_empty());
    }

    /// Данные каждого кадра свои, чтобы заметить перепутанное на диске.
    fn fill_numbered(h: &mut History, frames: std::ops::Range<i64>) {
        for i in frames {
            let pts = i * FRAME;
            let data = i.to_le_bytes().repeat(20);
            h.push_audio(0, AudioPacket { pts, data: vec![0; 10].into() });
            h.push_video(VideoPacket { pts, dts: pts, key: i % 30 == 0, data: data.into() });
        }
    }

    #[test]
    fn a_pin_keeps_everything_and_the_old_part_goes_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits { keep: 5 * SECOND, max_bytes: usize::MAX, spool: dir.path().into() };
        let mut h = History::new(1, limits);
        h.begin(format(1920));
        h.pin(Some(2 * SECOND));
        fill_numbered(&mut h, 0..900);
        h.begin(format(2560));
        fill_numbered(&mut h, 900..1800);
        assert!(h.bytes() < 7 * 30 * 160 + 60 * 30 * 10, "{}", h.bytes());
        let clips = h.cut(2 * SECOND, i64::MAX);
        let frames: Vec<i64> = clips
            .iter()
            .flat_map(|c| &c.video)
            .map(|p| i64::from_le_bytes(p.data.load().unwrap()[..8].try_into().unwrap()))
            .collect();
        assert!(frames.iter().copied().eq(60..1800), "{:?} {}", frames.first(), frames.len());
        assert_eq!(clips[0].audio[0].first().unwrap().pts, 60 * FRAME);

        // Метку сняли: память снова обычная, но начатый клип читается до конца.
        h.pin(None);
        fill_numbered(&mut h, 1800..1860);
        assert!(h.held() < 7 * SECOND);
        assert!(clips[0].video[0].data.load().is_ok());
        drop((clips, h));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_disk_that_refuses_is_reported_and_memory_stays_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("не папка");
        std::fs::write(&file, "").unwrap();
        let mut h = History::new(1, Limits { keep: 5 * SECOND, max_bytes: usize::MAX, spool: file });
        h.begin(format(1920));
        h.pin(Some(0));
        fill_numbered(&mut h, 0..900);
        assert!(h.take_trouble().is_some());
        assert!(h.take_trouble().is_none());
        // До снятия метки ничего не потеряно.
        assert_eq!(h.cut(0, i64::MAX)[0].video.len(), 900);
        h.pin(None);
        fill_numbered(&mut h, 900..930);
        assert!(h.held() < 7 * SECOND);
        assert!(!h.cut(26 * SECOND, i64::MAX).is_empty());
    }

    #[test]
    fn a_new_mark_does_not_spoil_a_clip_still_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = History::new(1, Limits { keep: 5 * SECOND, max_bytes: usize::MAX, spool: dir.path().into() });
        h.begin(format(1920));
        h.pin(Some(0));
        fill_numbered(&mut h, 0..600);
        let clip = h.cut(0, i64::MAX).remove(0);
        h.pin(None);
        h.pin(Some(18 * SECOND));
        fill_numbered(&mut h, 600..1200);
        assert!(h.take_trouble().is_none());
        for (i, packet) in clip.video.iter().enumerate() {
            assert_eq!(packet.data.load().unwrap()[..8], (i as i64).to_le_bytes());
        }
    }
}
