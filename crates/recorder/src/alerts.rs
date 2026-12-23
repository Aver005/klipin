//! Поломки, о которых надо сказать вслух. Короткие, вроде смены разрешения, молчат.

use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(6);
const REMIND: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Video,
    /// Номер дорожки.
    Audio(usize),
}

impl Trouble {
    /// Без картинки клипа нет совсем, напоминаем. Про звук хватит одного раза.
    fn insists(self) -> bool {
        self == Trouble::Video
    }
}

struct Active {
    trouble: Trouble,
    text: String,
    since: Instant,
    sounded: Option<Instant>,
}

#[derive(Default)]
pub struct Alerts {
    active: Vec<Active>,
}

impl Alerts {
    /// `true` — это новость и её стоит записать в журнал.
    pub fn raise(&mut self, trouble: Trouble, text: &str, now: Instant) -> bool {
        match self.active.iter_mut().find(|a| a.trouble == trouble) {
            Some(known) if known.text == text => false,
            Some(known) => {
                known.text = text.into();
                true
            }
            None => {
                self.active.push(Active { trouble, text: text.into(), since: now, sounded: None });
                true
            }
        }
    }

    /// Самая старая из нынешних поломок.
    pub fn first(&self) -> Option<&str> {
        self.active.first().map(|a| a.text.as_str())
    }

    pub fn is_active(&self, trouble: Trouble) -> bool {
        self.active.iter().any(|a| a.trouble == trouble)
    }

    /// `true` — поломка была и прошла.
    pub fn clear(&mut self, trouble: Trouble) -> bool {
        let before = self.active.len();
        self.active.retain(|a| a.trouble != trouble);
        self.active.len() != before
    }

    /// Пора ли пищать. Если человека за компом нет, ждём его возвращения.
    pub fn should_sound(&mut self, now: Instant, somebody_here: bool) -> bool {
        if !somebody_here {
            return false;
        }
        let mut sound = false;
        for alert in &mut self.active {
            let due = match alert.sounded {
                None => now.duration_since(alert.since) >= PATIENCE,
                Some(last) => alert.trouble.insists() && now.duration_since(last) >= REMIND,
            };
            if due {
                alert.sounded = Some(now);
                sound = true;
            }
        }
        sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_short_hiccup_is_silent() {
        let (mut alerts, start) = (Alerts::default(), Instant::now());
        assert!(alerts.raise(Trouble::Video, "режим сменился", start));
        assert!(!alerts.should_sound(start + seconds(2), true));
        assert!(alerts.clear(Trouble::Video));
        assert!(!alerts.should_sound(start + seconds(20), true));
    }

    #[test]
    fn lost_video_reminds_and_lost_sound_does_not() {
        let (mut alerts, start) = (Alerts::default(), Instant::now());
        alerts.raise(Trouble::Audio(1), "нет микрофона", start);
        assert!(alerts.should_sound(start + seconds(7), true));
        assert!(!alerts.should_sound(start + seconds(1000), true));
        alerts.raise(Trouble::Video, "нет кадров", start);
        assert!(alerts.should_sound(start + seconds(1001), true));
        assert!(alerts.should_sound(start + seconds(1400), true));
    }

    #[test]
    fn nobody_is_woken_at_night() {
        let (mut alerts, start) = (Alerts::default(), Instant::now());
        alerts.raise(Trouble::Video, "нет кадров", start);
        assert!(!alerts.should_sound(start + seconds(3600), false));
        assert!(alerts.should_sound(start + seconds(3601), true));
    }

    #[test]
    fn the_same_text_is_news_once() {
        let (mut alerts, now) = (Alerts::default(), Instant::now());
        assert!(alerts.raise(Trouble::Video, "а", now));
        assert!(!alerts.raise(Trouble::Video, "а", now));
        assert!(alerts.raise(Trouble::Video, "б", now));
    }
}
