//! Обработка звука без Windows: ровная шкала времени и сведение микрофона в один канал.

use crate::history::SECOND;

pub const RATE: i64 = 48_000;
/// Столько отсчётов на канал берёт за раз кодировщик AAC.
pub const BLOCK: usize = 1024;

/// Меньше этого расхождение чинится по одному отсчёту, на слух незаметно.
const NUDGE: i64 = SECOND / 300;
/// Больше этого это уже пауза или наложение, а не разный ход часов.
const JUMP: i64 = SECOND / 25;
/// Комп спал: дописывать часы тишины незачем, начинаем дорожку заново.
const RESTART: i64 = 10 * SECOND;

fn to_ticks(samples: i64) -> i64 {
    samples * SECOND / RATE
}

fn to_samples(ticks: i64) -> i64 {
    ticks * RATE / SECOND
}

/// Непрерывная дорожка: паузы заполняет тишиной, а часы звуковой карты подгоняет под часы
/// компа. Без этого за сутки записи звук уезжает от картинки на секунды.
pub struct Timeline {
    channels: usize,
    origin: Option<i64>,
    written: i64,
    pending: Vec<i16>,
}

impl Timeline {
    pub fn new(channels: usize) -> Self {
        Self { channels, origin: None, written: 0, pending: Vec::new() }
    }

    fn end(&self) -> Option<i64> {
        self.origin.map(|origin| origin + to_ticks(self.written))
    }

    fn restart_after_sleep(&mut self, at: i64) {
        if self.end().is_some_and(|end| (at - end).abs() > RESTART) {
            *self = Self::new(self.channels);
        }
    }

    fn append(&mut self, samples: &[i16]) {
        self.pending.extend_from_slice(samples);
        self.written += (samples.len() / self.channels) as i64;
    }

    fn append_silence(&mut self, frames: i64) {
        self.pending.resize(self.pending.len() + frames as usize * self.channels, 0);
        self.written += frames;
    }

    /// Кладёт звук, первый отсчёт которого записан в момент `at`.
    pub fn push(&mut self, at: i64, samples: &[i16]) {
        self.restart_after_sleep(at);
        self.origin.get_or_insert(at);
        let drift = at - self.end().unwrap_or(at);
        let frame = self.channels;
        if drift > JUMP {
            self.append_silence(to_samples(drift));
            self.append(samples);
        } else if drift < -JUMP {
            let overlap = to_samples(-drift) as usize * frame;
            self.append(samples.get(overlap..).unwrap_or_default());
        } else if drift > NUDGE && samples.len() >= frame {
            self.append(samples);
            self.append(&samples[samples.len() - frame..]);
        } else if drift < -NUDGE && samples.len() >= frame {
            self.append(&samples[..samples.len() - frame]);
        } else {
            self.append(samples);
        }
    }

    /// Звука нет: дотягивает дорожку тишиной до `until`.
    pub fn fill(&mut self, until: i64) {
        self.restart_after_sleep(until);
        self.origin.get_or_insert(until);
        let gap = until - self.end().unwrap_or(until);
        if gap > JUMP {
            self.append_silence(to_samples(gap));
        }
    }

    /// Следующий полный блок для кодировщика и время его начала.
    pub fn take_block(&mut self) -> Option<(i64, Vec<i16>)> {
        let size = BLOCK * self.channels;
        if self.pending.len() < size {
            return None;
        }
        let queued = (self.pending.len() / self.channels) as i64;
        let at = self.origin? + to_ticks(self.written - queued);
        Some((at, self.pending.drain(..size).collect()))
    }
}

/// Тише этого оба канала молчат, решать нечего.
const QUIET: f32 = 0.003;
/// Канал тише соседа в 30 раз (30 дБ) считаем пустым.
const EMPTY: f32 = 1.0 / 30.0;

/// Сводит микрофон в один канал. На звуковой карте с двумя входами микрофон занимает один,
/// второй пустой: тогда берём только живой, без потери громкости.
pub struct MonoMix {
    level: [f32; 2],
    weight: [f32; 2],
    target: [f32; 2],
}

impl Default for MonoMix {
    fn default() -> Self {
        Self { level: [0.0; 2], weight: [0.5; 2], target: [0.5; 2] }
    }
}

impl MonoMix {
    pub fn mix(&mut self, stereo: &[i16]) -> Vec<i16> {
        self.listen(stereo);
        stereo
            .as_chunks::<2>()
            .0
            .iter()
            .map(|frame| {
                let mut sum = 0.0;
                for (channel, &sample) in frame.iter().enumerate() {
                    // Плавный переход, чтобы смена канала не щёлкнула.
                    let step = (self.target[channel] - self.weight[channel]).clamp(-0.0005, 0.0005);
                    self.weight[channel] += step;
                    sum += sample as f32 * self.weight[channel];
                }
                sum.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
            })
            .collect()
    }

    fn listen(&mut self, stereo: &[i16]) {
        let seconds = stereo.len() as f32 / 2.0 / RATE as f32;
        let fade = 0.6f32.powf(seconds);
        for (channel, level) in self.level.iter_mut().enumerate() {
            let peak = stereo.iter().skip(channel).step_by(2).map(|s| s.unsigned_abs()).max().unwrap_or(0);
            *level = (*level * fade).max(peak as f32 / 32768.0);
        }
        let [left, right] = self.level;
        if left.max(right) < QUIET {
            return;
        }
        self.target = if right < left * EMPTY {
            [1.0, 0.0]
        } else if left < right * EMPTY {
            [0.0, 1.0]
        } else {
            [0.5, 0.5]
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(t: &mut Timeline) -> Vec<(i64, Vec<i16>)> {
        std::iter::from_fn(|| t.take_block()).collect()
    }

    #[test]
    fn blocks_follow_each_other_without_gaps() {
        let mut t = Timeline::new(1);
        for i in 0..100 {
            t.push(5 * SECOND + i * SECOND / 100, &[1; 480]);
        }
        let blocks = drain(&mut t);
        assert_eq!(blocks[0].0, 5 * SECOND);
        for pair in blocks.windows(2) {
            assert!((pair[1].0 - pair[0].0 - to_ticks(BLOCK as i64)).abs() <= 1);
        }
    }

    #[test]
    fn a_pause_becomes_silence_and_sound_returns_in_place() {
        let mut t = Timeline::new(1);
        t.push(0, &[7; 480]);
        t.push(SECOND, &[7; 4800]);
        let all: Vec<i16> = drain(&mut t).into_iter().flat_map(|b| b.1).collect();
        assert_eq!(all.iter().position(|&s| s == 0), Some(480));
        assert_eq!(all[480..].iter().position(|&s| s == 7), Some(48_000 - 480));
    }

    #[test]
    fn a_card_with_another_clock_does_not_drift_away() {
        // Карта отдаёт на 0,05% больше отсчётов, чем проходит времени: за час набежало бы 1,8 с.
        for extra in [-0.0005, 0.0005] {
            let mut t = Timeline::new(2);
            let mut real = 0.0;
            for _ in 0..360_000 {
                t.push(real as i64, &[1; 960]);
                real += 480.0 / (RATE as f64 * (1.0 + extra)) * SECOND as f64;
                t.pending.clear();
            }
            assert!((t.end().unwrap() - real as i64).abs() < SECOND / 100, "{extra}");
        }
    }

    #[test]
    fn overlapping_sound_is_cut_not_doubled() {
        let mut t = Timeline::new(1);
        t.push(0, &[1; 48_000]);
        t.push(SECOND / 2, &[2; 48_000]);
        assert!((t.end().unwrap() - SECOND * 3 / 2).abs() < SECOND / 1000);
    }

    #[test]
    fn silence_fills_a_track_nobody_plays_into() {
        let mut t = Timeline::new(2);
        t.fill(0);
        t.fill(SECOND);
        assert_eq!(t.written, RATE);
    }

    #[test]
    fn hours_of_sleep_do_not_become_hours_of_silence() {
        let mut t = Timeline::new(2);
        t.push(0, &[1; 4096]);
        t.fill(8 * 3600 * SECOND);
        t.push(8 * 3600 * SECOND, &[1; 4096]);
        assert!(t.pending.len() <= 4096);
        assert_eq!(t.take_block().unwrap().0, 8 * 3600 * SECOND);
    }

    fn settle(mix: &mut MonoMix, frame: [i16; 2]) -> i16 {
        *mix.mix(&frame.repeat(9600)).last().unwrap()
    }

    #[test]
    fn a_microphone_in_one_channel_keeps_its_loudness() {
        let mut mix = MonoMix::default();
        assert_eq!(settle(&mut mix, [8000, 1]), 8000);
        assert_eq!(settle(&mut MonoMix::default(), [0, 8000]), 8000);
    }

    #[test]
    fn a_real_stereo_microphone_is_averaged() {
        assert_eq!(settle(&mut MonoMix::default(), [8000, 4000]), 6000);
    }

    #[test]
    fn silence_does_not_change_the_choice() {
        let mut mix = MonoMix::default();
        settle(&mut mix, [8000, 1]);
        for _ in 0..60 {
            settle(&mut mix, [2, 2]);
        }
        assert_eq!(mix.target, [1.0, 0.0]);
    }
}
