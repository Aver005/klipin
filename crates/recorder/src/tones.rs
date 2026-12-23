//! Готовые звуки. Рисуем их сами: ни файлов, ни чужих лицензий.

pub const RATE: u32 = 48_000;

#[derive(Clone, Copy)]
enum Shape {
    Sine,
    /// Мягкий квадрат, как в старых приставках.
    Chip,
}

/// Одна нота: высота плавно идёт от `from` к `to` (0 — пауза) и затухает.
#[derive(Clone, Copy)]
struct Note {
    from: f32,
    to: f32,
    ms: u32,
    shape: Shape,
    /// Во сколько раз нота стихает к концу.
    fade: f32,
}

const fn note(pitch: f32, ms: u32) -> Note {
    Note { from: pitch, to: pitch, ms, shape: Shape::Sine, fade: 1.5 }
}

const fn chip(pitch: f32, ms: u32) -> Note {
    Note { shape: Shape::Chip, ..note(pitch, ms) }
}

const fn glide(from: f32, to: f32, ms: u32) -> Note {
    Note { from, to, ..note(from, ms) }
}

const fn knock(pitch: f32, ms: u32) -> Note {
    Note { fade: 40.0, ..note(pitch, ms) }
}

pub struct Tone {
    pub id: &'static str,
    pub title: &'static str,
    notes: &'static [Note],
}

pub const TONES: [Tone; 10] = [
    Tone { id: "ding", title: "Дзинь", notes: &[note(880.0, 70), note(1318.5, 150)] },
    Tone { id: "soft", title: "Мягкий", notes: &[note(523.3, 110), note(659.3, 110), note(784.0, 200)] },
    Tone { id: "coin", title: "Монетка", notes: &[chip(987.8, 70), chip(1318.5, 220)] },
    Tone { id: "glass", title: "Стекло", notes: &[knock(2093.0, 260)] },
    Tone { id: "drop", title: "Капля", notes: &[glide(620.0, 1500.0, 80)] },
    Tone { id: "tick", title: "Тик", notes: &[note(1046.5, 60)] },
    Tone { id: "wood", title: "Дерево", notes: &[knock(640.0, 70)] },
    Tone {
        id: "low",
        title: "Тревога",
        notes: &[note(330.0, 180), note(0.0, 80), note(330.0, 180), note(0.0, 80), note(247.0, 350)],
    },
    Tone { id: "down", title: "Вниз", notes: &[note(659.3, 120), note(523.3, 120), note(392.0, 260)] },
    Tone { id: "buzz", title: "Отказ", notes: &[chip(155.6, 140), note(0.0, 60), chip(155.6, 260)] },
];

pub fn find(id: &str) -> Option<&'static Tone> {
    TONES.iter().find(|tone| tone.id == id)
}

impl Tone {
    /// Отсчёты одного канала, от -1 до 1.
    pub fn samples(&self) -> Vec<f32> {
        self.notes.iter().flat_map(|note| note.samples()).collect()
    }
}

impl Note {
    fn samples(self) -> impl Iterator<Item = f32> {
        let count = RATE * self.ms / 1000;
        let mut phase = 0.0f32;
        (0..count).map(move |i| {
            let along = i as f32 / count as f32;
            phase = (phase + (self.from + (self.to - self.from) * along) / RATE as f32).fract();
            let sine = (phase * std::f32::consts::TAU).sin();
            let value = match self.shape {
                Shape::Sine => sine,
                Shape::Chip => (sine * 4.0).tanh() * 0.6,
            };
            // Мягкие края ноты, иначе щёлкает.
            let edge = (i.min(count - i) as f32 / (RATE as f32 * 0.006)).min(1.0);
            value * edge * self.fade.powf(-along)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tone_sounds_and_fits_the_scale() {
        for tone in &TONES {
            let samples = tone.samples();
            let peak = samples.iter().fold(0.0f32, |max, s| max.max(s.abs()));
            assert!(peak > 0.3 && peak <= 1.0, "{}: {peak}", tone.id);
            assert!(samples[0].abs() < 0.01 && samples.last().unwrap().abs() < 0.05, "{} щёлкает", tone.id);
            assert!(samples.len() < RATE as usize * 2);
        }
    }

    #[test]
    fn names_do_not_repeat() {
        let mut ids: Vec<_> = TONES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TONES.len());
    }
}
