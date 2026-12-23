//! Память последних минут: сжатые кадры и звук. Старое уходит целыми группами кадров,
//! поэтому любой вырезанный клип начинается с опорного кадра и сразу играет.

use std::collections::VecDeque;
use std::sync::Arc;

/// Одна секунда в единицах всех меток времени (100 нс).
pub const SECOND: i64 = 10_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoFormat {
    pub size: (u32, u32),
    /// Запись `hvcC` для MP4.
    pub config: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoPacket {
    pub pts: i64,
    pub dts: i64,
    pub key: bool,
    pub data: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioPacket {
    pub pts: i64,
    pub data: Arc<[u8]>,
}

/// Отрезок с одним размером кадра. Игра сменила разрешение — начинается новый.
struct Epoch {
    format: Arc<VideoFormat>,
    packets: VecDeque<VideoPacket>,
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

    pub fn bytes(&self) -> usize {
        let audio: usize = self.audio.iter().flatten().map(|p| p.data.len()).sum();
        self.video.iter().map(|p| p.data.len()).sum::<usize>() + audio
    }
}

pub struct History {
    keep: i64,
    max_bytes: usize,
    epochs: VecDeque<Epoch>,
    audio: Vec<VecDeque<AudioPacket>>,
    bytes: usize,
}

impl History {
    pub fn new(audio_tracks: usize, keep: i64, max_bytes: usize) -> Self {
        Self { keep, max_bytes, epochs: VecDeque::new(), audio: (0..audio_tracks).map(|_| VecDeque::new()).collect(), bytes: 0 }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn held(&self) -> i64 {
        let first = self.epochs.front().and_then(|e| e.packets.front());
        let last = self.epochs.back().and_then(|e| e.packets.back());
        first.zip(last).map_or(0, |(a, b)| b.pts - a.pts)
    }

    pub fn begin(&mut self, format: VideoFormat) {
        self.epochs.push_back(Epoch { format: Arc::new(format), packets: VecDeque::new() });
    }

    pub fn push_video(&mut self, packet: VideoPacket) {
        let Some(epoch) = self.epochs.back_mut() else { return };
        if epoch.packets.is_empty() && !packet.key {
            return;
        }
        let newest = packet.pts;
        self.bytes += packet.data.len();
        epoch.packets.push_back(packet);
        self.evict(newest);
    }

    pub fn push_audio(&mut self, track: usize, packet: AudioPacket) {
        // Картинки может не быть всю ночь, а звук идёт: свой край у него отдельный.
        let edge = packet.pts - self.keep - SECOND;
        self.bytes += packet.data.len();
        let track = &mut self.audio[track];
        track.push_back(packet);
        while track.front().is_some_and(|p| p.pts < edge) {
            self.bytes -= track.pop_front().map_or(0, |p| p.data.len());
        }
    }

    fn evict(&mut self, newest: i64) {
        while let Some(next) = self.second_group_start() {
            if next > newest - self.keep && self.bytes <= self.max_bytes {
                break;
            }
            self.drop_first_group();
            for track in &mut self.audio {
                while track.front().is_some_and(|p| p.pts < next) {
                    self.bytes -= track.pop_front().map_or(0, |p| p.data.len());
                }
            }
        }
    }

    fn second_group_start(&self) -> Option<i64> {
        let mut epochs = self.epochs.iter();
        let same = epochs.next()?.packets.iter().skip(1).find(|p| p.key);
        same.or_else(|| epochs.find_map(|e| e.packets.front())).map(|p| p.pts)
    }

    fn drop_first_group(&mut self) {
        let Some(epoch) = self.epochs.front_mut() else { return };
        while let Some(packet) = epoch.packets.pop_front() {
            self.bytes -= packet.data.len();
            if epoch.packets.front().is_some_and(|p| p.key) {
                return;
            }
        }
        self.epochs.pop_front();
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
        let mut h = History::new(1, 5 * SECOND, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        assert!(h.held() >= 5 * SECOND - FRAME && h.held() < 6 * SECOND, "{}", h.held());
        let clips = h.cut(0, i64::MAX);
        assert!(clips[0].video[0].key);
        assert_eq!(h.bytes(), clips[0].bytes());
    }

    #[test]
    fn a_cut_reaches_back_to_the_keyframe() {
        let mut h = History::new(1, 60 * SECOND, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        let clip = &h.cut(10 * SECOND + SECOND / 2, 15 * SECOND)[0];
        assert_eq!(clip.video[0].pts, 300 * FRAME);
        assert!((clip.duration() - 5 * SECOND).abs() <= FRAME);
        assert!(clip.audio[0].iter().all(|p| p.pts >= 300 * FRAME && p.pts <= 15 * SECOND));
    }

    #[test]
    fn a_new_frame_size_gives_a_second_clip_and_loses_nothing() {
        let mut h = History::new(1, 60 * SECOND, usize::MAX);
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
        let mut h = History::new(1, 5 * SECOND, usize::MAX);
        h.begin(format(1920));
        fill(&mut h, 0, 10);
        h.begin(format(2560));
        fill(&mut h, 10, 20);
        assert_eq!(h.cut(0, i64::MAX).len(), 1);
        assert!(h.held() < 6 * SECOND);
    }

    #[test]
    fn the_byte_limit_drops_whole_groups_but_keeps_the_last() {
        let mut h = History::new(1, 60 * SECOND, 10_000);
        h.begin(format(1920));
        fill(&mut h, 0, 20);
        assert!(h.bytes() <= 10_000);
        assert!(h.cut(0, i64::MAX)[0].video[0].key);
        let mut tiny = History::new(1, 60 * SECOND, 1);
        tiny.begin(format(1920));
        fill(&mut tiny, 0, 3);
        assert!(!tiny.cut(0, i64::MAX).is_empty());
    }

    #[test]
    fn the_end_keeps_the_frame_other_frames_lean_on() {
        let mut h = History::new(0, 60 * SECOND, usize::MAX);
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
        let mut h = History::new(1, 5 * SECOND, usize::MAX);
        for i in 0..1000 {
            h.push_audio(0, AudioPacket { pts: i * SECOND, data: vec![0; 10].into() });
        }
        assert!(h.bytes() <= 80, "{}", h.bytes());
    }

    #[test]
    fn nothing_is_kept_before_the_first_keyframe() {
        let mut h = History::new(0, SECOND, usize::MAX);
        h.push_video(VideoPacket { pts: 0, dts: 0, key: true, data: vec![1].into() });
        h.begin(format(1920));
        h.push_video(VideoPacket { pts: 1, dts: 1, key: false, data: vec![1].into() });
        assert_eq!(h.bytes(), 0);
        assert!(h.cut(0, 10).is_empty());
    }
}
