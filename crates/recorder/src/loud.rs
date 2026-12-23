//! Громкие моменты: крик или взрыв раздвигает клип, как убийство в CS2.
//!
//! Порог не в децибелах, а в редкости: громче, чем почти всегда в этой игре. Замер на старых
//! клипах показал, что сравнение с последними секундами не работает, а с долгой памятью работает.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::history::SECOND;

/// Громкость считаем кусками по 100 мс и сглаживаем за полсекунды: щелчок — ещё не момент.
const PIECE: i64 = SECOND / 10;
const SMOOTH: usize = 5;
/// Подряд идущий шум это одно событие, новое — после такой паузы.
const PAUSE: i64 = 5 * SECOND;
/// За столько кусков услышанное забывается наполовину, около 20 минут.
const HALF_LIFE: f32 = 12_000.0;
const QUIETEST: i32 = -90;
const BINS: usize = 90;

/// Чей это звук. От этого зависит, что считать обычным.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Game,
    /// Человек: молчание не в счёт, сравниваем только с его же речью.
    Person,
}

/// Как часто ставить метки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zeal {
    Off,
    Rare,
    Usual,
    Often,
}

impl From<u8> for Zeal {
    fn from(level: u8) -> Self {
        [Zeal::Off, Zeal::Rare, Zeal::Usual, Zeal::Often][level.min(3) as usize]
    }
}

impl Voice {
    /// Громче какой доли времени должно быть.
    fn rarity(self, zeal: Zeal) -> f32 {
        match (self, zeal) {
            (_, Zeal::Off) => 1.0,
            (Voice::Game, Zeal::Rare) => 0.99,
            (Voice::Game, Zeal::Usual) => 0.98,
            (Voice::Game, Zeal::Often) => 0.95,
            (Voice::Person, Zeal::Rare) => 0.97,
            (Voice::Person, Zeal::Usual) => 0.95,
            (Voice::Person, Zeal::Often) => 0.90,
        }
    }

    /// Тише этого не слушаем вовсе.
    fn gate(self) -> f32 {
        match self {
            Voice::Game => -70.0,
            Voice::Person => -50.0,
        }
    }

    /// И заметно громче середины: в ровном меню редкое ещё не значит громкое.
    fn above_middle(self) -> f32 {
        match self {
            Voice::Game => 3.0,
            Voice::Person => 8.0,
        }
    }

    /// Столько надо послушать, прежде чем судить: три минуты игры или полминуты речи.
    fn learned(self) -> f32 {
        match self {
            Voice::Game => 1800.0,
            Voice::Person => 300.0,
        }
    }
}

/// Сколько времени звучала каждая громкость, по одному децибелу на ячейку.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Habit {
    bins: Vec<f32>,
}

impl Habit {
    fn add(&mut self, level: f32) {
        self.bins.resize(BINS, 0.0);
        let fade = 0.5f32.powf(1.0 / HALF_LIFE);
        self.bins.iter_mut().for_each(|bin| *bin *= fade);
        self.bins[((level as i32 - QUIETEST).max(0) as usize).min(BINS - 1)] += 1.0;
    }

    fn total(&self) -> f32 {
        self.bins.iter().sum()
    }

    /// Громкость, которую не превышала такая доля времени.
    fn level_at(&self, share: f32) -> f32 {
        let mut left = self.total() * share;
        for (i, &bin) in self.bins.iter().enumerate() {
            if left <= bin {
                let inside = if bin > 0.0 { left / bin } else { 0.0 };
                return QUIETEST as f32 + i as f32 + inside;
            }
            left -= bin;
        }
        0.0
    }
}

/// Слушает одну дорожку.
struct Ear {
    voice: Voice,
    piece: (i64, f32, u32),
    recent: Vec<f32>,
    last_loud: i64,
}

impl Ear {
    fn new(voice: Voice) -> Self {
        Self { voice, piece: (0, 0.0, 0), recent: Vec::new(), last_loud: i64::MIN / 2 }
    }

    /// Собирает кусок в 100 мс. `Some` — кусок готов: его начало и сглаженная громкость.
    fn collect(&mut self, at: i64, power: f32) -> Option<(i64, f32)> {
        let (start, sum, count) = self.piece;
        if count > 0 && (0..PIECE).contains(&(at - start)) {
            self.piece = (start, sum + power, count + 1);
            return None;
        }
        self.piece = (at, power, 1);
        if count == 0 {
            return None;
        }
        // Был перерыв: старое с новым не сглаживаем.
        if !(0..PIECE * 3).contains(&(at - start)) {
            self.recent.clear();
        }
        self.recent.push(sum / count as f32);
        if self.recent.len() > SMOOTH {
            self.recent.remove(0);
        }
        let mean = self.recent.iter().sum::<f32>() / self.recent.len() as f32;
        (self.recent.len() == SMOOTH).then(|| (start, 10.0 * (mean + 1e-10).log10()))
    }
}

/// Привычная громкость игр и людей. Живёт между запусками, чтобы не учиться каждый раз.
#[derive(Default, Serialize, Deserialize)]
struct Memory {
    games: HashMap<String, Habit>,
    people: HashMap<String, Habit>,
}

pub struct Loudness {
    ears: Vec<(String, Ear)>,
    memory: Memory,
    changed: bool,
}

impl Loudness {
    /// `tracks` — имя и род каждой дорожки по порядку.
    pub fn new(tracks: impl IntoIterator<Item = (String, Voice)>, memory: Option<&[u8]>) -> Self {
        let memory = memory.and_then(|bytes| serde_json::from_slice(bytes).ok()).unwrap_or_default();
        Self { ears: tracks.into_iter().map(|(name, voice)| (name, Ear::new(voice))).collect(), memory, changed: false }
    }

    /// Очередной кусочек дорожки. `Some` — здесь начался громкий момент.
    pub fn hear(&mut self, track: usize, game: &str, at: i64, power: f32, zeal: Zeal) -> Option<i64> {
        let (name, ear) = self.ears.get_mut(track)?;
        let (start, level) = ear.collect(at, power)?;
        let voice = ear.voice;
        if level < voice.gate() {
            return None;
        }
        let habit = match voice {
            Voice::Game => self.memory.games.entry(game.into()).or_default(),
            Voice::Person => self.memory.people.entry(name.clone()).or_default(),
        };
        let known = habit.total() >= voice.learned();
        let bar = habit.level_at(voice.rarity(zeal)).max(habit.level_at(0.5) + voice.above_middle());
        habit.add(level);
        self.changed = true;
        if zeal == Zeal::Off || !known || level <= bar {
            return None;
        }
        let is_new = start - ear.last_loud > PAUSE;
        ear.last_loud = start;
        is_new.then_some(start)
    }

    /// Память для записи на диск, если в ней что-то новое.
    pub fn take_memory(&mut self) -> Option<Vec<u8>> {
        std::mem::take(&mut self.changed).then(|| serde_json::to_vec(&self.memory).ok()).flatten()
    }
}

pub fn memory_path(home: &Path) -> std::path::PathBuf {
    home.join("loudness.json")
}

/// Средняя мощность отсчётов, от 0 до 1.
pub fn power(samples: &[i16]) -> f32 {
    let sum: f32 = samples.iter().map(|&s| (s as f32 / 32768.0).powi(2)).sum();
    sum / samples.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: i64 = SECOND / 50;

    struct Player {
        loudness: Loudness,
        now: i64,
    }

    impl Player {
        fn new() -> Self {
            let tracks = [("Игра".to_string(), Voice::Game), ("Микрофон".to_string(), Voice::Person)];
            Self { loudness: Loudness::new(tracks, None), now: 0 }
        }

        /// Звук такой громкости, слегка живой, как настоящий.
        fn play(&mut self, track: usize, db: f32, seconds: i64) -> Vec<i64> {
            let mut marks = Vec::new();
            for i in 0..seconds * 50 {
                let level = db + ((i / 10) % 7) as f32 * 0.5;
                let power = 10f32.powf(level / 10.0);
                marks.extend(self.loudness.hear(track, "Игра", self.now, power, Zeal::Usual));
                self.now += STEP;
            }
            marks
        }
    }

    #[test]
    fn an_explosion_in_a_quiet_game_is_one_mark() {
        let mut p = Player::new();
        assert!(p.play(0, -40.0, 300).is_empty());
        let from = p.now;
        let marks = p.play(0, -18.0, 3);
        assert_eq!(marks.len(), 1);
        assert!((from..from + SECOND).contains(&marks[0]));
        assert!(p.play(0, -40.0, 30).is_empty());
    }

    #[test]
    fn a_game_that_always_roars_is_not_marked_for_roaring() {
        let mut p = Player::new();
        p.play(0, -12.0, 600);
        assert!(p.play(0, -12.0, 120).is_empty());
    }

    #[test]
    fn a_shout_is_measured_against_speech_not_silence() {
        let mut p = Player::new();
        for _ in 0..30 {
            assert!(p.play(1, -35.0, 3).is_empty(), "обычная речь");
            p.play(1, -75.0, 10);
        }
        assert_eq!(p.play(1, -15.0, 2).len(), 1);
    }

    #[test]
    fn nothing_is_judged_before_it_is_known() {
        let mut p = Player::new();
        p.play(0, -40.0, 60);
        assert!(p.play(0, -10.0, 2).is_empty());
    }

    #[test]
    fn what_was_learned_survives_a_restart() {
        let mut p = Player::new();
        p.play(0, -40.0, 300);
        let memory = p.loudness.take_memory().unwrap();
        assert!(p.loudness.take_memory().is_none());
        p.loudness = Loudness::new([("Игра".to_string(), Voice::Game)], Some(&memory));
        assert_eq!(p.play(0, -15.0, 2).len(), 1);
        // Битая память — просто учимся заново.
        Loudness::new([("Игра".to_string(), Voice::Game)], Some(b"{"));
    }
}
